// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounded, read-only projections. The host retains its topology and resources.
//! Reuse verified local projections of committed definitions. Pending edits
//! always use a separate, batch-local view.
use super::{
    fail,
    geometry::{Cylinder, Orientation},
    Host, Mesh, Result,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use formo_api::{
    Contact, CylinderEstimate, FaceFilter, FaceHit, Failure, Outcome, PreviewView,
    ThicknessEstimate, Topology,
};
use sculta_core::{
    features,
    math::{Aabb, Vec3},
    render, spatial, FaceSelector, MeshInvariants, PolyMesh,
};
use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
};

mod reuse;
pub(super) use reuse::Reuse;

mod picking;
pub(super) use picking::{cast, classify, nearest, trace};

/// A FORMO face with inner rings may need many triangles in the spatial index.
/// Keep its source and outer-loop center so a selector returns one face.
#[derive(Clone)]
pub(super) struct HoledFace {
    pub center: Vec3,
    pub pieces: usize,
    pub holes: usize,
}

#[derive(Clone)]
pub(super) struct Surface {
    mesh: PolyMesh,
    orientation: Orientation,
    origin: Vec3,
    loose: usize,
    holed: HashMap<u32, HoledFace>,
    topology: OnceLock<Topology>,
    picking: OnceLock<Arc<picking::Index>>,
    // Same scope and lifetime as the verified orientation-specific projection.
    // No world offset, document identifier, or caller-selected handle is cached.
    features: OnceLock<Arc<formo_api::FeatureReport>>,
    bounds: OnceLock<Aabb>,
    work: usize,
    cylinder: Option<Cylinder>,
}

impl Surface {
    pub fn primitive(mesh: &Mesh) -> Self {
        let mut holed = HashMap::new();
        Self::new(
            mesh.surface(&mut holed),
            Vec3::ZERO,
            mesh.loose_edges(),
            holed,
            mesh.source(),
        )
    }

    pub fn new(
        mesh: PolyMesh,
        origin: Vec3,
        loose: usize,
        holed: HashMap<u32, HoledFace>,
        cylinder: Option<Cylinder>,
    ) -> Self {
        let work = mesh.verts.len()
            + mesh
                .faces
                .iter()
                .map(|face| face.verts.len())
                .sum::<usize>();
        Self {
            mesh,
            work,
            bounds: OnceLock::new(),
            orientation: Orientation::default(),
            origin,
            loose,
            holed,
            topology: OnceLock::new(),
            picking: OnceLock::new(),
            features: OnceLock::new(),
            cylinder,
        }
    }

    fn bounds(&self) -> Aabb {
        *self.bounds.get_or_init(|| self.mesh.aabb())
    }

    pub(super) fn oriented(mut self, orientation: Orientation) -> Arc<Self> {
        self.set_orientation(orientation);
        Arc::new(self)
    }

    fn set_orientation(&mut self, orientation: Orientation) {
        if orientation == self.orientation {
            return;
        }
        // A new orientation may have been cloned from a previously queried one.
        self.bounds.take();
        self.picking.take();
        self.features.take();
        // A scaled occurrence always starts from the canonical surface.
        // Keep variant reuse restricted to exact rigid permutations.
        if let Some(scale) = orientation.stretch {
            self.mesh.scale(Vec3::from_array(scale.map(f64::from_bits)));
        }
        let delta = orientation.relative_to(self.orientation);
        if delta.mirrored {
            // Sculta reflects analytic surfaces and reverses the face rings
            // and corner attributes together, retaining outward normals.
            self.mesh.scale(Vec3::new(1., -1., 1.));
        }
        let transform = |p: Vec3| Vec3::from_array(delta.apply(p.to_array()));
        self.origin = transform(self.origin);
        for face in self.holed.values_mut() {
            face.center = transform(face.center);
        }
        self.orientation = orientation;
        if delta.frame.is_none() && delta.degrees == 0 {
            return;
        }
        // Scale above took care of winding. Rotate both the projected
        // vertices and their analytic tags using the remaining exact frame.
        let rotation = delta.proper();
        for v in &mut self.mesh.verts {
            let [x, y, z] = v.to_array();
            *v = Vec3::from_array(rotation.map(|[a, b, c]| a * x + b * y + c * z));
        }
        for surface in &mut self.mesh.surfaces {
            *surface = surface.rotated_mat3(&rotation);
        }
    }

    fn topology(&self) -> &Topology {
        self.topology.get_or_init(|| {
            let inv = MeshInvariants::compute(&self.mesh);
            let closed = inv.watertight && self.loose == 0 && !self.mesh.faces.is_empty();
            let solid =
                closed && inv.components == 1 && inv.degenerate_faces == 0 && inv.is_valid_solid();
            Topology {
                boundary_edges: inv.boundary_edges,
                loose_edges: self.loose,
                non_manifold_edges: inv.non_manifold_edges,
                non_manifold_vertices: inv.non_manifold_verts,
                degenerate_faces: inv.degenerate_faces,
                shells: inv.components,
                watertight: closed,
                consistent_winding: inv.consistent_winding,
                area_m2: inv.surface_area,
                volume_m3: solid.then_some(inv.volume),
            }
        })
    }

    fn solid(&self) -> Result<()> {
        if self.topology().volume_m3.is_none() {
            return fail(
                "solid_required",
                "Use one closed, outward-oriented shell without loose edges.",
            );
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Cache {
    surfaces: HashMap<String, Vec<Arc<Surface>>>,
    pub(super) surface_stamps: HashMap<String, (String, usize)>,
    // Original and edited versions can coexist after a split in this recipe.
    replacements: HashMap<String, Vec<Arc<Surface>>>,
    // Independent groups retain their own geometry and history. Only a
    // verified, immutable projection is reusable for this one request.
    primitives: HashMap<([u64; 3], u32, Orientation), Arc<Surface>>,
    analyses: usize,
    work: usize,
    rendered: bool,
}

impl Cache {
    pub fn invalidate(&mut self, id: &str) {
        self.surfaces.remove(id);
        self.surface_stamps.remove(id);
        self.replacements.remove(id);
    }

    pub fn reserve_render(&mut self, size: usize) -> Result<()> {
        if self.rendered || !(128..=512).contains(&size) {
            return fail(
                "limit",
                "Request one image per batch, between 128 and 512 pixels.",
            );
        }
        self.rendered = true;
        Ok(())
    }

    pub fn reserve_object(&mut self) -> Result<()> {
        if self.analyses >= formo_api::MAX_ANALYSES {
            return fail(
                "limit",
                "Inspect at most 64 objects per batch, counting repeated queries.",
            );
        }
        self.analyses += 1;
        Ok(())
    }

    pub fn locate(
        &mut self,
        host: &impl Host,
        object: Projection,
        pending: Option<Mesh>,
        member: Option<&Mesh>,
        replacement: bool,
    ) -> Result<Located> {
        // A live group without a placement stores its vertices in world space.
        // The host rejects unsupported matrices, assemblies and managed openings.
        let offset = object.pose.origin;
        self.reserve_object()?;
        let orientation = object.pose.orientation;
        let id = object.id;
        let owner = object.prototype_id.as_ref().unwrap_or(&id);
        // Reuse identical rigid orientations within the bounded analysis budget.
        let cache = if replacement {
            &mut self.replacements
        } else {
            &mut self.surfaces
        };
        let variants = cache.entry(owner.clone()).or_default();
        let data = if let Some(found) = variants.iter().find(|s| s.orientation == orientation) {
            Arc::clone(found)
        } else {
            // The key is available only for generated or proven primitives.
            // A live cylinder tag alone is never a proof of the actual mesh.
            let key = if variants.is_empty() {
                pending
                    .as_ref()
                    .or(member)
                    .and_then(Mesh::primitive_key)
                    .map(|(size, segments)| (size, segments, orientation))
            } else {
                None
            };
            let data = if let Some(found) = key.and_then(|k| self.primitives.get(&k)) {
                Arc::clone(found)
            } else {
                // An exact signed permutation can be undone losslessly.
                // Oblique projections must start at the source, otherwise a
                // previous query can change a stored cylinder rim by one ulp.
                let data = if let Some(first) = variants
                    .first()
                    .filter(|s| s.orientation.stretch.is_none() && orientation.stretch.is_none()
                        && s.orientation.aligned() && orientation.aligned())
                {
                    first.as_ref().clone().oriented(orientation)
                } else if let Some(primitive) = pending {
                    Surface::primitive(&primitive).oriented(orientation)
                } else {
                    host.surface(owner, orientation, member)?
                };
                if let Some(key) = key {
                    self.primitives.insert(key, Arc::clone(&data));
                }
                data
            };
            variants.push(Arc::clone(&data));
            data
        };
        // Each placement still consumes the full logical budget.
        self.work += data.work;
        if self.work > 131_072 {
            return fail("limit", "Split the analysis into smaller batches.");
        }
        let offset = Vec3::from_array(offset) + data.origin;
        if !offset.is_finite() {
            return fail("range", "Invalid placement.");
        }
        Ok(Located { id, offset, data })
    }
}

/// Geometry and pose suffice for analysis, including a container's own
/// mesh without pretending that the whole container is an editable leaf.
#[derive(Clone)]
pub(super) struct Projection {
    pub id: String,
    pub prototype_id: Option<String>,
    pub pose: super::hierarchy::Pose,
}

pub(super) struct Located {
    id: String,
    offset: Vec3,
    data: Arc<Surface>,
}

impl Located {
    pub fn export_step(self, representation: formo_api::StepRepresentation) -> Result<Outcome> {
        self.data.solid()?;
        super::step::export(
            self.id,
            &self.data.mesh,
            self.offset,
            self.data.origin,
            &self.data.holed,
            self.data.cylinder.map(|c| (c, self.data.orientation)),
            representation,
        )
    }

    pub fn quantities(&self) -> (f64, Option<f64>) {
        let t = self.data.topology();
        (t.area_m2, t.volume_m3)
    }

    pub fn inspect(self) -> Outcome {
        Outcome::Inspection {
            id: self.id,
            topology: self.data.topology().clone(),
        }
    }

    pub fn section(self, z: f64) -> Result<Outcome> {
        self.data.solid()?;
        let mesh = &self.data.mesh;
        let local = z - self.offset.z;
        let bb = self.data.bounds();
        if !local.is_finite() || local <= bb.min.z || local >= bb.max.z {
            return fail(
                "section_plane",
                "Choose a world Z strictly inside the shell bounds.",
            );
        }
        let result = spatial::section_z(mesh, local);
        Ok(Outcome::Section {
            id: self.id,
            z,
            area_m2: result.area,
            perimeter_m: result.perimeter,
            loops: result.loops,
        })
    }

    pub fn clearance(self, other: Self) -> Result<Outcome> {
        if self.id == other.id {
            return fail("same_object", "Choose two different objects.");
        }
        self.data.solid()?;
        other.data.solid()?;
        let (gap_m, contact, flush_tolerance_m) = self.gap_to(&other)?;
        Ok(Outcome::Clearance {
            a: self.id,
            b: other.id,
            gap_m,
            contact,
            flush_tolerance_m,
        })
    }

    /// Both inputs have already passed the same single-shell check.
    fn gap_to(&self, other: &Self) -> Result<(f64, Contact, f64)> {
        // Relative coordinates avoid adding a large shared world origin twice.
        let a = &self.data.mesh;
        let b = &other.data.mesh;
        let delta = other.offset - self.offset;
        let shifted;
        let relative = if delta == Vec3::ZERO {
            b
        } else {
            shifted = {
                let mut mesh = b.clone();
                mesh.translate(delta);
                mesh
            };
            &shifted
        };
        let scale = self
            .data
            .bounds()
            .size()
            .len()
            .max(other.data.bounds().size().len());
        let report = spatial::clearance(a, relative);
        if !report.min_distance.is_finite() {
            return fail("geometry", "No finite gap for these surfaces.");
        }
        let contact = if report.intersecting {
            Contact::LikelyOverlap
        } else if report.flush_contact {
            Contact::ContactOrThinOverlap
        } else {
            Contact::Separated
        };
        Ok((report.min_distance, contact, scale * 1e-4))
    }

    fn face_mesh(&self) -> Result<&PolyMesh> {
        if self.data.mesh.faces.is_empty() || self.data.loose != 0 {
            return fail(
                "faces_required",
                "Use a mesh with faces and no loose edges.",
            );
        }
        Ok(&self.data.mesh)
    }

    pub fn features(self) -> Result<Outcome> {
        let report = self.feature_report()?;
        Ok(Outcome::Features {
            id: self.id,
            planar_regions: report.planes.len(),
            cylinder_count: report.cylinders.len(),
            cylinders: report.cylinders,
            sampled_thickness: report.sampled_thickness,
        })
    }

    pub fn feature_report(&self) -> Result<formo_api::FeatureReport> {
        let mesh = self.face_mesh()?;
        let local = self
            .data
            .features
            .get_or_init(|| Arc::new(self.local_features(mesh)));
        let mut report = local.as_ref().clone();
        for plane in &mut report.planes {
            plane.centroid = (Vec3::from_array(plane.centroid) + self.offset).to_array();
        }
        for cylinder in &mut report.cylinders {
            cylinder.center = (Vec3::from_array(cylinder.center) + self.offset).to_array();
        }
        Ok(report)
    }

    fn local_features(&self, mesh: &PolyMesh) -> formo_api::FeatureReport {
        let report = features::extract_features(mesh);
        let planes = report
            .planes
            .into_iter()
            .take(16)
            .map(|item| formo_api::PlaneEstimate {
                normal: item.normal,
                centroid: item.centroid,
                area_m2: item.area,
                faces: item.face_count,
            })
            .collect();
        let cylinders = report
            .cylinders
            .into_iter()
            .take(32)
            .map(|item| CylinderEstimate {
                kind: item.kind,
                axis: item.axis,
                center: item.center,
                radius_m: item.radius,
                height_m: item.height,
                arc_degrees: item.arc_deg,
                faces: item.face_count,
            })
            .collect();
        let sampled_thickness = if self.data.topology().volume_m3.is_some() {
            report.wall_thickness.map(|v| ThicknessEstimate {
                min_m: v.min,
                samples: v.samples,
            })
        } else {
            None
        };
        formo_api::FeatureReport {
            planes,
            cylinders,
            sampled_thickness,
        }
    }

    pub fn faces(self, by: FaceFilter, offset: usize, limit: usize) -> Result<Outcome> {
        let mesh = self.face_mesh()?;
        let indices = selector(by).select(mesh);
        let mut items = Vec::new();
        let mut total = 0;
        let mut remaining = indices.as_slice();
        while let Some(&i) = remaining.first() {
            let source = mesh.faces[i].op_id;
            let hole = self.data.holed.get(&source);
            let n = hole.map_or(1, |h| h.pieces);
            // Source triangles are contiguous. A selector hitting only a
            // subset cannot be reported as a successful full-face match.
            if hole.is_some()
                && (remaining.len() < n
                    || remaining[n - 1] != i + n - 1
                    || mesh.faces[i + n - 1].op_id != source)
            {
                return fail(
                    "face_mapping",
                    "The selection covers only part of a holed face.",
                );
            }
            if total >= offset && items.len() < limit {
                let center = hole.map_or_else(|| mesh.face_centroid(i), |h| h.center);
                items.push(FaceHit {
                    center: (center + self.offset).to_array(),
                    normal: mesh.face_normal(i).to_array(),
                    area_m2: (i..i + n).map(|j| mesh.face_area(j)).sum(),
                    holes: hole.map_or(0, |h| h.holes),
                });
            }
            total += 1;
            remaining = &remaining[n..];
        }
        Ok(Outcome::Faces {
            id: self.id,
            by,
            total,
            items,
        })
    }

    pub fn render(self, size: usize) -> Result<Outcome> {
        let png_base64 = image(self.face_mesh()?, PreviewView::Quad, size)?;
        Ok(Outcome::Render {
            id: self.id,
            size,
            png_base64,
        })
    }
}

/// Check every selected placement even when it lies far from all the others.
/// Page only the output. Counting all hits makes an empty page unambiguous.
pub(super) fn check_clearances(
    parts: Vec<Located>,
    max_gap_m: f64,
    offset: usize,
    limit: usize,
    control: &super::RequestControl,
) -> Result<Outcome> {
    for (index, part) in parts.iter().enumerate() {
        control.check()?;
        part.data.solid().map_err(|mut failure| {
            failure.item = Some(index);
            failure
        })?;
    }
    // Bound the same faceted surfaces and use the same relative translation
    // as gap_to. Sculta treats distances below 1e-12 times the larger
    // diagonal as contact. Allow that and roundoff when pruning, even for
    // max_gap=0. The final comparison always uses the measured gap.
    let bounds: Vec<_> = parts
        .iter()
        .map(|part| {
            let bounds = part.data.bounds();
            let scale = bounds.min.len().max(bounds.max.len()).max(1e-12);
            (bounds, 4e-12 * scale)
        })
        .collect();
    // Repeated placements of one definition with the same orientation
    // share a Surface. For that pair the exact calculation depends only on
    // this projection and the ordered, unrounded relative translation.
    // The parts retain the Arc owners throughout this local lookup.
    let mut repeated = HashMap::new();
    let mut total = 0;
    let mut items = Vec::new();
    for (i, left) in parts.iter().enumerate() {
        let (a, pad) = bounds[i];
        for (right, &(b, other_pad)) in parts[i + 1..].iter().zip(&bounds[i + 1..]) {
            control.check()?;
            let delta = right.offset - left.offset;
            let relative = Aabb {
                min: b.min + delta,
                max: b.max + delta,
            };
            if !a.overlaps(&relative, max_gap_m + pad.max(other_pad)) {
                continue;
            }
            let (gap_m, contact, flush_tolerance_m) =
                if parts.len() > 2 && Arc::ptr_eq(&left.data, &right.data) {
                    let key = (Arc::as_ptr(&left.data), delta.to_array().map(f64::to_bits));
                    match repeated.entry(key) {
                        std::collections::hash_map::Entry::Occupied(value) => *value.get(),
                        std::collections::hash_map::Entry::Vacant(slot) => {
                            *slot.insert(left.gap_to(right)?)
                        }
                    }
                } else {
                    left.gap_to(right)?
                };
            if gap_m > max_gap_m {
                continue;
            }
            if total >= offset && items.len() < limit {
                items.push(formo_api::ClearanceHit {
                    a: left.id.clone(),
                    b: right.id.clone(),
                    gap_m,
                    contact,
                    flush_tolerance_m,
                });
            }
            total += 1;
        }
    }
    Ok(Outcome::Clearances {
        pairs: parts.len() * (parts.len() - 1) / 2,
        ids: parts.into_iter().map(|part| part.id).collect(),
        max_gap_m,
        total,
        items,
    })
}

fn image(mesh: &PolyMesh, view: PreviewView, size: usize) -> Result<String> {
    render::render_view_png_bytes(mesh, size, view.as_str())
        .map(|bytes| STANDARD.encode(bytes))
        .map_err(|_| Failure::new("render", "Could not render this geometry."))
}

pub(super) fn render_selection(
    parts: Vec<Located>,
    view: PreviewView,
    size: usize,
) -> Result<Outcome> {
    let png_base64 = render_parts(parts.iter().map(|part| (part, part.offset)), view, size)?;
    Ok(Outcome::RenderSelection {
        ids: parts.into_iter().map(|part| part.id).collect(),
        view,
        size,
        png_base64,
    })
}

pub(super) fn render_assembly(
    id: String,
    variants: &[Located],
    poses: impl ExactSizeIterator<Item = (u8, [f64; 3])> + Clone,
    view: PreviewView,
    size: usize,
) -> Result<Outcome> {
    let parts = poses.map(|(slot, origin)| {
        let part = &variants[slot as usize];
        (part, Vec3::from_array(origin) + part.data.origin)
    });
    let png_base64 = render_parts(parts, view, size)?;
    Ok(Outcome::RenderSelection {
        ids: vec![id],
        view,
        size,
        png_base64,
    })
}

/// Both explicit selections and assembly previews use the same ordered
/// geometry, camera and output. Count expanded geometry before appending:
/// a small shared source can otherwise produce an arbitrarily large scene.
fn render_parts<'a>(
    parts: impl ExactSizeIterator<Item = (&'a Located, Vec3)> + Clone,
    view: PreviewView,
    size: usize,
) -> Result<String> {
    // 8,192 boxes at 8 vertices + 24 face corners each. Explicit
    // selection also charges its existing 131,072 analysis budget.
    const MAX_PREVIEW_WORK: usize = 262_144;
    let (mut vertices, mut faces, mut surfaces, mut work) = (0, 0, 0, 0);
    for (index, (part, offset)) in parts.clone().enumerate() {
        let mesh = part.face_mesh().map_err(|mut failure| {
            failure.item = Some(index);
            failure
        })?;
        if !offset.is_finite() {
            return fail("range", "Invalid placement.");
        }
        work += part.data.work;
        if work > MAX_PREVIEW_WORK {
            return fail(
                "limit",
                "Preview up to 262144 expanded vertices and face corners.",
            );
        }
        vertices += mesh.verts.len();
        faces += mesh.faces.len();
        surfaces += mesh.surfaces.len();
    }
    let (first, origin) = parts
        .clone()
        .next()
        .ok_or_else(|| Failure::new("limit", "Select at least one object."))?;
    if parts.len() == 1 {
        return image(&first.data.mesh, view, size);
    }
    // Assemble only this selection, in coordinates relative to its first
    // placement. Appending preserves separate faces and analytic surfaces.
    let mut scene = PolyMesh::new();
    scene.verts.reserve_exact(vertices);
    scene.faces.reserve_exact(faces);
    scene.surfaces.reserve_exact(surfaces);
    for (part, offset) in parts {
        let vertices = scene.verts.len();
        let surfaces = scene.surfaces.len();
        scene.append_mesh(&part.data.mesh);
        let shift = offset - origin;
        if shift == Vec3::ZERO {
            continue;
        }
        for v in &mut scene.verts[vertices..] {
            *v += shift;
        }
        for surface in &mut scene.surfaces[surfaces..] {
            *surface = surface.translated(shift);
        }
    }
    image(&scene, view, size)
}

fn selector(by: FaceFilter) -> FaceSelector {
    use FaceFilter::*;
    match by {
        Top => FaceSelector::Top,
        Bottom => FaceSelector::Bottom,
        Front => FaceSelector::Front,
        Back => FaceSelector::Back,
        Left => FaceSelector::Left,
        Right => FaceSelector::Right,
        Sides => FaceSelector::Sides,
        MaxX => FaceSelector::MaxX,
        MinX => FaceSelector::MinX,
        MaxY => FaceSelector::MaxY,
        MinY => FaceSelector::MinY,
        MaxZ => FaceSelector::MaxZ,
        MinZ => FaceSelector::MinZ,
    }
}

/// Project triangles under one source face. Never expose a bridge diagonal
/// as a selectable, editable or serialized edge.
pub(super) fn add_holed_face(
    mesh: &mut PolyMesh,
    source: u32,
    outer: impl ExactSizeIterator<Item = usize>,
    holes: usize,
    pieces: impl ExactSizeIterator<Item = [usize; 3]>,
) -> HoledFace {
    let count = outer.len();
    let center = outer.fold(Vec3::ZERO, |sum, i| sum + mesh.verts[i]) / count as f64;
    let grouping = HoledFace {
        center,
        holes,
        pieces: pieces.len(),
    };
    for t in pieces {
        mesh.add_face(t.to_vec(), source, None);
    }
    grouping
}

pub(super) fn intact(rings: &[&[u32]], triangles: &[[u32; 3]]) -> bool {
    use std::collections::HashMap;
    let key = |a: u32, b: u32| (a.min(b), a.max(b));
    let mut edges = HashMap::<_, usize>::new();
    for &[a, b, c] in triangles {
        for pair in [key(a, b), key(b, c), key(c, a)] {
            *edges.entry(pair).or_default() += 1;
        }
    }
    for &ring in rings {
        for (&a, &b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            if edges.remove(&key(a, b)) != Some(1) {
                return false;
            }
        }
    }
    edges.values().all(|&n| n == 2)
}
