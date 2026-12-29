// SPDX-License-Identifier: GPL-3.0-or-later
//! Isolated primitives. A placement and its mesh are stored separately, just
//! as in a FORMO document. Quantize only at the model's float32 storage boundary.
use super::{fail, Result};
use formo_api::Measurement;
use sculta_core::{math::Vec3, primitives, PolyMesh};
use serde::{Deserialize, Serialize, Serializer};
use std::{
    borrow::Cow,
    sync::{Arc, OnceLock},
};

pub type Point = [f64; 3];

/// One quad for each directed boundary segment, including hole walls.
/// Both editable prisms and local face pulls use this winding convention.
pub(super) fn swept_walls<'a>(
    ring: &'a [usize],
    top: impl Fn(usize) -> usize + 'a,
) -> impl Iterator<Item = [usize; 4]> + 'a {
    super::explicit::boundary(ring).map(move |[a, b]| [a, b, top(b), top(a)])
}

/// Scale before normalizing so tiny and very large finite directions work.
pub(super) fn direction(value: Point) -> Option<Vec3> {
    let largest = value.iter().map(|v| v.abs()).fold(0., f64::max);
    (largest > 0. && value.iter().all(|v| v.is_finite()))
        .then(|| Vec3::from_array(value.map(|v| v / largest)).normalized())
}

mod orientation;
mod prism;
mod scaling;
pub(super) use scaling::{extend_scale_bounds, ScalePivot};
mod stroke;
pub(super) use orientation::Orientation;
pub(super) use prism::orthogonal_profile;
mod bounds;
pub(super) use bounds::{placed, projects_accurately, Extent, DISPLAY_TOLERANCE_M};

/// Small immutable parametric primitives keep snapshots and history cheap.
/// The only tessellation is the one used by diagnostics and the file/host boundary.
#[derive(Clone, Debug)]
pub struct Mesh {
    size: Point,
    wire_mesh: Option<Arc<WireMesh>>,
    // Geometry projections key on the immutable wire, not the current
    // paint, visibility or edit trail. Never clone all faces to change a row.
    edits: Option<Arc<ElementData>>,
}

#[derive(Clone, Debug, Default)]
struct ElementData {
    pictures: Option<Arc<[super::textures::Reference]>>,
    section_circle: Option<Radial>,
    equator: Option<Radial>,
    attributes: Option<Arc<formo_api::MeshAttributes>>,
    history: Option<Arc<Vec<formo_api::TopologyChange>>>,
}

/// Saved as an advisory source in the existing group extension dictionary.
/// Always compare the actual mesh before requesting analytic reconstruction.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Cylinder {
    pub radius: f64,
    pub height: f64,
    pub segments: u32,
}

/// Authored circle or regular polygon. Preserve the radial seam, exact
/// requested radius and the distinction between smooth and hard walls.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Radial {
    pub height: f64,
    pub radius: f64,
    pub sides: u32,
    pub smooth: bool,
}

impl Radial {
    pub(super) fn vertex(&self, i: u32) -> [f64; 2] {
        let turn = 4 * i;
        let (x, y) = if turn % self.sides == 0 {
            match turn / self.sides {
                0 => (1., 0.),
                1 => (0., 1.),
                2 => (-1., 0.),
                _ => (0., -1.),
            }
        } else {
            let (s, c) = (std::f64::consts::TAU * f64::from(i) / f64::from(self.sides)).sin_cos();
            (c, s)
        };
        [self.radius * x, self.radius * y]
    }
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct WireMesh {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radial: Option<Radial>,
    pub points: Vec<Point>,
    #[serde(skip)]
    pub bounds: [Point; 2],
    pub edges: Cow<'static, [[usize; 2]]>,
    pub faces: Cow<'static, [Vec<usize>]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cylinder: Option<Cylinder>,
    /// Optional rings for leading cap faces, indexed in the same point array.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<Vec<Vec<usize>>>,
    /// Derived local projection of a holed profile. Both caps share the
    /// same triangulation, reversing bottom winding during analysis.
    #[serde(skip)]
    pub pieces: Vec<[u32; 3]>,
    /// A local curve number for a rim, zero for a smooth wall joint.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub edge_roles: Vec<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explicit: Option<Box<super::explicit::Graph>>,
    #[serde(skip)]
    pub projections: bounds::Projections,
}

impl Cylinder {
    pub(super) fn tagged(
        self,
        offset: Point,
        scale: f64,
        orientation: Orientation,
    ) -> meshbrep::TaggedMesh {
        use meshbrep::primitives::{frustum, Transform};
        let mut transform = Transform::translate(offset.map(|x| x * scale));
        // Keep the canonical seam for all upright cylinders. An inclined
        // axis needs the proper rotation, never a reflected analytic frame.
        if orientation.frame.is_some() {
            for (row, basis) in transform.0.iter_mut().zip(orientation.proper()) {
                row[..3].copy_from_slice(&basis);
            }
        }
        frustum(
            self.height * scale,
            self.radius * scale,
            self.radius * scale,
            self.segments,
            &transform,
        )
    }

    fn wire(self) -> WireMesh {
        let n = self.segments as usize;
        let tagged = self.tagged([0.; 3], 1., Orientation::default());
        // meshbrep 0.4.0 emits bottom then top. Store each quad and cap
        // intact. Construction diagonals must never become editable edges.
        let points: Vec<_> = tagged
            .positions
            .into_iter()
            .map(|p| p.map(|x| f64::from(x as f32)))
            .collect();
        let bounds = WireMesh::bounds_of(&points);
        WireMesh::prism(points, bounds, (0..n).collect(), vec![], vec![], Some(self))
    }
}

impl WireMesh {
    pub(super) fn bounds_of(points: &[Point]) -> [Point; 2] {
        let mut bounds = [points[0]; 2];
        for &point in &points[1..] {
            crate::include_position(&mut bounds, point);
        }
        bounds
    }

    pub(super) fn flags(&self, edge: usize) -> u8 {
        self.explicit.as_ref().map_or_else(
            || {
                u8::from(
                    self.edge_roles.get(edge) == Some(&0)
                        && (self.cylinder.is_some() || self.radial.is_some_and(|r| r.smooth)),
                )
            },
            |g| g.flags[edge],
        )
    }

    pub(super) fn holes_at(&self, index: usize) -> &[Vec<usize>] {
        self.holes.get(index).map_or(&[], Vec::as_slice)
    }

    // The bottom and top rings share indices at a constant offset. Only
    // smooth extrusions use both rim IDs and soft wall seams.
    fn prism(
        points: Vec<Point>,
        bounds: [Point; 2],
        outer: Vec<usize>,
        inner: Vec<Vec<usize>>,
        pieces: Vec<[u32; 3]>,
        cylinder: Option<Cylinder>,
    ) -> Self {
        let n = points.len() / 2;
        let mut faces = Vec::with_capacity(n + 2);
        let mut edges = Vec::with_capacity(n * 3);
        let mut edge_roles = Vec::with_capacity(if cylinder.is_some() { n * 3 } else { 0 });
        let bottom = |ring: &Vec<usize>| ring.iter().rev().copied().collect::<Vec<_>>();
        let top = |ring: &Vec<usize>| ring.iter().map(|i| i + n).collect::<Vec<_>>();
        faces.push(bottom(&outer));
        faces.push(top(&outer));
        for ring in std::iter::once(&outer).chain(&inner) {
            for wall @ [i, j, top_j, top_i] in swept_walls(ring, |v| v + n) {
                faces.push(Vec::from(wall));
                edges.extend([[i, j], [top_i, top_j], [i, top_i]]);
                if cylinder.is_some() {
                    edge_roles.extend([1, 2, 0]);
                }
            }
        }
        let holes = if inner.is_empty() {
            Vec::new()
        } else {
            vec![
                inner.iter().map(bottom).collect(),
                inner.iter().map(top).collect(),
            ]
        };
        Self {
            points,
            bounds,
            edges: Cow::Owned(edges),
            faces: Cow::Owned(faces),
            cylinder,
            radial: None,
            holes,
            edge_roles,
            explicit: None,
            projections: Default::default(),
            pieces,
        }
    }
}

struct Template {
    points: Vec<Point>,
    edges: Vec<[usize; 2]>,
    faces: Vec<Vec<usize>>,
}

impl Template {
    fn from_surface(surface: PolyMesh) -> Self {
        let mut edges = vec![];
        let faces = surface
            .faces
            .iter()
            .map(|face| {
                let vertices = &face.verts;
                for (&a, &b) in vertices.iter().zip(vertices.iter().cycle().skip(1)) {
                    if !edges.contains(&[b, a]) {
                        edges.push([a, b]);
                    }
                }
                vertices.to_vec()
            })
            .collect();
        Self {
            points: surface.verts.iter().map(|p| p.to_array()).collect(),
            edges,
            faces,
        }
    }
}

impl Serialize for Mesh {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        self.wire().serialize(serializer)
    }
}

pub fn coordinate(value: f64) -> Result<f64> {
    let stored = f64::from(value as f32);
    if !stored.is_finite() || stored.abs() > 1.0e9 {
        return fail(
            "range",
            "Use finite model coordinates within one billion metres.",
        );
    }
    Ok(stored)
}

pub fn point(p: Point) -> Result<Point> {
    Ok([coordinate(p[0])?, coordinate(p[1])?, coordinate(p[2])?])
}

/// Can a requested coordinate (metres) survive storing both the translation
/// and local coordinate, then projecting their sum? Use half the weld spacing
/// so two independently placed endpoints cannot drift by more than 0.1 mm.
pub fn placement_fits(origin: f64, offset: f64) -> bool {
    let (Ok(base), Ok(local)) = (coordinate(origin), coordinate(offset)) else {
        return false;
    };
    let within = |error: f64| error.abs() < DISPLAY_TOLERANCE_M;
    within(base - origin)
        && within(local - offset)
        && coordinate(base + local).is_ok_and(|world| within(world - (origin + offset)))
}

/// Keep the specified location, including displacement along its own edge.
/// Two independently stored endpoints share a 0.1 mm weld tolerance.
pub(super) fn precise_point(p: Point, message: &'static str) -> Result<Point> {
    let stored = point(p)?;
    if stored.iter().zip(p).any(|(a, b)| (a - b).abs() >= 0.00005) {
        return fail("precision", message);
    }
    Ok(stored)
}

fn length(value: f64) -> Result<f64> {
    let stored = coordinate(value)?;
    // The mesh welds vertices at 0.1 mm. A collapsed side cannot round trip.
    if stored <= 1e-4 {
        return fail("size", "Each side must exceed the 0.1 mm weld tolerance.");
    }
    if (value - stored).abs() >= DISPLAY_TOLERANCE_M {
        return fail(
            "precision",
            "The requested length loses precision at file storage.",
        );
    }
    Ok(stored)
}

impl Mesh {
    /// A frozen occurrence can only be shown and pasted against the same
    /// immutable definition. A box without wire storage is defined by size.
    pub(super) fn same_snapshot(&self, other: &Self) -> bool {
        fn same<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
            match (a, b) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
        }
        self.size == other.size
            && same(&self.wire_mesh, &other.wire_mesh)
            && same(&self.edits, &other.edits)
    }

    pub fn rectangle(x: f64, y: f64) -> Result<Self> {
        Ok(Self {
            size: [length(x)?, length(y)?, 0.],
            wire_mesh: None,
            edits: None,
        })
    }

    /// Check the whole profile after local storage, placement and projection.
    /// Looking at the diagonal alone can hide cancellation at the other corners.
    pub(super) fn verify_profile(
        &self,
        origin: Point,
        size: [f64; 2],
        orientation: Orientation,
    ) -> Result<()> {
        let saved_origin = point(origin)?;
        for [a, b] in [[0., 0.], [1., 0.], [1., 1.], [0., 1.]] {
            let requested = orientation.apply([a * size[0], b * size[1], 0.]);
            let actual = orientation.apply([a * self.size[0], b * self.size[1], 0.]);
            for i in 0..3 {
                let shown = coordinate(saved_origin[i] + actual[i])?;
                if (shown - (origin[i] + requested[i])).abs() >= DISPLAY_TOLERANCE_M {
                    return fail(
                        "precision",
                        "A profile corner loses precision in this plane.",
                    );
                }
            }
        }
        Ok(())
    }

    pub fn cuboid(x: f64, y: f64, z: f64) -> Result<Self> {
        Ok(Self {
            size: [length(x)?, length(y)?, length(z)?],
            wire_mesh: None,
            edits: None,
        })
    }

    /// A raster definition participates in placement, sharing and bounds only.
    /// Its support corners must never become vertices, edges or face loops.
    pub(super) fn from_pictures(pictures: Vec<super::textures::Reference>) -> Self {
        let points: Vec<_> = pictures.iter().flat_map(|image| image.plane_points()).collect();
        let mut mesh = Self::from_graph(WireMesh {
            bounds: WireMesh::bounds_of(&points),
            points: Vec::new(),
            edges: Cow::Borrowed(&[]),
            faces: Cow::Borrowed(&[]),
            explicit: None,
            radial: None,
            cylinder: None,
            edge_roles: Vec::new(),
            holes: Vec::new(),
            pieces: Vec::new(),
            projections: Default::default(),
        });
        mesh.edit_data().pictures = Some(pictures.into());
        mesh
    }

    pub(super) fn pictures(&self) -> Option<&[super::textures::Reference]> {
        self.edits.as_ref()?.pictures.as_deref()
    }

    pub(super) fn from_graph(wire: WireMesh) -> Self {
        Self {
            size: [0.; 3],
            wire_mesh: Some(Arc::new(wire)),
            edits: None,
        }
    }

    pub fn linework(
        points: Vec<Point>,
        edges: Option<Vec<[usize; 2]>>,
        scale: f64,
    ) -> Result<Self> {
        super::linework::build(points, edges, scale).map(Self::from_graph)
    }

    pub(super) fn explicit(
        input: formo_api::MeshTopology,
        scale: f64,
        ids: &mut Vec<u16>,
    ) -> Result<Self> {
        super::explicit::build(input, scale, ids).map(Self::from_graph)
    }

    pub(super) fn attributes(&self) -> Option<&formo_api::MeshAttributes> {
        self.attribute_table().map(Arc::as_ref)
    }

    pub(super) fn attribute_table(&self) -> Option<&Arc<formo_api::MeshAttributes>> {
        self.edits.as_ref()?.attributes.as_ref()
    }

    fn edit_data(&mut self) -> &mut ElementData {
        Arc::make_mut(self.edits.get_or_insert_with(Arc::default))
    }

    pub(super) fn set_attributes(&mut self, attributes: formo_api::MeshAttributes) {
        self.edit_data().attributes = (!attributes.is_empty()).then(|| Arc::new(attributes));
    }

    pub(super) fn has_hidden_elements(&self) -> bool {
        self.wire_mesh
            .as_ref()
            .and_then(|m| m.explicit.as_ref())
            .is_some_and(|g| g.has_hidden)
            || self
                .attributes()
                .is_some_and(|a| a.faces.iter().any(|f| f.hidden))
    }

    pub(super) fn is_explicit(&self) -> bool {
        self.wire_mesh
            .as_ref()
            .is_some_and(|w| w.explicit.is_some())
    }

    pub(super) fn history(&self) -> Option<&Arc<Vec<formo_api::TopologyChange>>> {
        self.edits.as_ref()?.history.as_ref()
    }

    pub(super) fn attach_history(&mut self, history: Arc<Vec<formo_api::TopologyChange>>) {
        if !history.is_empty() || self.history().is_some() {
            assert!(
                self.is_explicit(),
                "only explicit graphs carry edit history"
            );
            self.edit_data().history = (!history.is_empty()).then_some(history);
        }
    }

    /// Mixed graphs keep a count of edges outside all face loops.
    pub(super) fn loose_edges(&self) -> usize {
        self.wire_mesh.as_ref().map_or(0, |mesh| {
            if mesh.faces.is_empty() {
                mesh.edges.len()
            } else {
                mesh.explicit.as_ref().map_or(0, |g| g.loose)
            }
        })
    }

    pub fn polygon(vertices: Vec<[f64; 2]>, holes: Vec<Vec<[f64; 2]>>, scale: f64) -> Result<Self> {
        super::profile::build(vertices, holes, scale).map(Self::from_graph)
    }

    /// Reconstruct a stored, ordered XY face. Its plane is zero, but the
    /// original sign at each corner participates in FM endpoint identity.
    pub(super) fn stored_profile(
        outer: Vec<[f64; 2]>,
        holes: Vec<Vec<[f64; 2]>>,
        negative_z: impl IntoIterator<Item = usize>,
    ) -> Result<Self> {
        let mut wire = super::profile::build(outer, holes, 1.)?;
        for i in negative_z {
            let Some(p) = wire.points.get_mut(i) else {
                return fail("geometry", "Invalid stored profile corner.");
            };
            p[2] = -0.;
        }
        Ok(Self::from_graph(wire))
    }

    pub(super) fn radial(&self) -> Option<Radial> {
        self.wire_mesh.as_ref()?.radial
    }

    pub(super) fn authored_curve(&self) -> bool {
        self.has_rims() && self.source().is_none()
    }

    pub(super) fn has_rims(&self) -> bool {
        self.wire_mesh
            .as_ref()
            .is_some_and(|wire| !wire.edge_roles.is_empty())
    }

    pub(super) fn regular_profile(source: Radial) -> Result<Self> {
        let Radial {
            radius,
            sides,
            height,
            ..
        } = source;
        if !(3..=super::profile::MAX_CORNERS as u32).contains(&sides) {
            return fail("segments", "Use 3 to 512 sides for a radial profile.");
        }
        length(radius)?;
        let points = (0..sides).map(|i| source.vertex(i)).collect();
        let mut wire = super::profile::build(points, vec![], 1.)?;
        if wire.points.len() != sides as usize {
            return fail("size", "Use a larger radius or fewer sides.");
        }
        wire.radial = Some(Radial {
            height: 0.,
            ..source
        });
        wire.edge_roles = vec![1; wire.edges.len()];
        let mut mesh = Self::from_graph(wire);
        if height != 0. {
            mesh.extrude(height)?;
        }
        Ok(mesh)
    }

    pub(super) fn verify_radial(&self, origin: Point, frame: Orientation) -> Result<()> {
        let wire = self.wire();
        let radial = wire.radial.expect("regular profile");
        let center = point(origin)?;
        for (i, &p) in wire.points.iter().enumerate() {
            let [x, y] = radial.vertex(i as u32 % radial.sides);
            let goal = frame.apply([
                x,
                y,
                if i < radial.sides as usize {
                    0.
                } else {
                    radial.height
                },
            ]);
            let actual = frame.apply(p);
            for j in 0..3 {
                if (coordinate(center[j] + actual[j])? - (origin[j] + goal[j])).abs()
                    >= DISPLAY_TOLERANCE_M
                {
                    return fail("precision", "A rim point loses precision at this location.");
                }
            }
        }
        Ok(())
    }

    pub fn cylinder(radius: f64, height: f64, segments: u32) -> Result<Self> {
        if !(3..=2048).contains(&segments) {
            return fail("segments", "Use 3 to 2048 sides for a cylinder.");
        }
        let radius = length(radius)?;
        let height = length(height)?;
        let c = Cylinder {
            radius,
            height,
            segments,
        };
        // Two points within one welding cell can share a vertex. Use the
        // diagonal as a conservative lower bound, including f32 rounding.
        let chord = 2. * radius * (std::f64::consts::PI / f64::from(segments)).sin();
        if chord <= 1e-4 * std::f64::consts::SQRT_2 + radius * f64::from(f32::EPSILON) * 2. {
            return fail(
                "size",
                "Use fewer segments or a larger radius to retain each rim vertex.",
            );
        }
        Ok(Self {
            size: [radius, radius, height],
            wire_mesh: Some(Arc::new(c.wire())),
            edits: None,
        })
    }

    #[cfg(feature = "python")]
    pub(super) fn indexed_transfer(&self) -> bool {
        self.wire_mesh.as_ref().is_some_and(|wire| {
            if wire.explicit.is_some() {
                true
            } else if let Some(cylinder) = wire.cylinder {
                cylinder.segments >= 256
            } else {
                let base = if self.size[2] > 0. {
                    wire.points.len() / 2
                } else {
                    wire.points.len()
                };
                base >= 128
            }
        })
    }

    // A boxed template and a tagged cylinder are completely determined by
    // these stored dimensions. Never key an arbitrary wire by its bounds.
    pub(super) fn primitive_key(&self) -> Option<([u64; 3], u32)> {
        let segments = match &self.wire_mesh {
            Some(wire) => wire.cylinder?.segments,
            None => 0,
        };
        Some((self.size.map(f64::to_bits), segments))
    }

    /// All local shape changes replace the wire or use Arc::make_mut.
    /// A weak key never extends the lifetime of the underlying geometry.
    pub(super) fn projection_source(&self) -> Option<std::sync::Weak<WireMesh>> {
        self.wire_mesh.as_ref().map(Arc::downgrade)
    }

    pub fn source(&self) -> Option<Cylinder> {
        self.wire_mesh.as_ref().and_then(|w| w.cylinder)
    }

    pub(super) fn is_profile(&self) -> bool {
        self.size[2] == 0. && self.pictures().is_none() && !self.is_explicit() && self.loose_edges() == 0
    }

    // A canonical rectangle and a four-point polygon can encode the same
    // face. Resolve this ambiguity identically after an FM or live read.
    pub(super) fn existing_profile(&self, measured: bool) -> Self {
        if !self.is_profile() || self.has_rims() {
            return self.clone();
        }
        if let Some(wire) = self.wire_mesh.as_ref() {
            if let [[0., 0., 0.], [x, 0., 0.], [u, y, 0.], [0., v, 0.]] = wire.points.as_slice() {
                if x == u
                    && y == v
                    && *x > 0.
                    && *y > 0.
                    && (!measured || wire.points.iter().flatten().all(|v| v.is_sign_positive()))
                {
                    return Self {
                        size: [*x, *y, 0.],
                        wire_mesh: None,
                        edits: self.edits.clone(),
                    };
                }
            }
        }
        self.clone()
    }

    pub(super) fn fill_profile(&mut self) -> Result<()> {
        if self.pictures().is_some() { return fail("reference_image", "Choose a wire to fill."); }
        let Some(source) = self.wire_mesh.as_deref().filter(|w| w.explicit.is_none()) else {
            return fail(
                "not_wire",
                "Choose an independent group containing only loose edges.",
            );
        };
        self.wire_mesh = Some(Arc::new(super::profile::fill(source)?));
        Ok(())
    }

    pub(super) fn is_solid(&self) -> bool {
        self.size[2] > 0.
    }

    /// Move only the local top. The topology, profile projection, curve roles
    /// and every coordinate of the base remain unchanged.
    pub(super) fn set_height(&mut self, value: f64) -> Result<()> {
        if !self.is_solid() {
            return fail(
                "not_prism",
                "Choose an independent box, extruded profile or cylinder.",
            );
        }
        let height = length(value)?;
        if self.size[2] == height {
            return Ok(());
        }
        if let Some(mesh) = self.wire_mesh.as_mut() {
            let wire = Arc::make_mut(mesh);
            wire.projections = Default::default();
            let start = wire.points.len() / 2;
            for point in &mut wire.points[start..] {
                point[2] = height;
            }
            wire.bounds[1][2] = height;
            if let Some(r) = wire.radial.as_mut() {
                r.height = height;
            }
            if let Some(c) = wire.cylinder.as_mut() {
                c.height = height;
            }
        }
        self.size[2] = height;
        Ok(())
    }

    pub fn extrude(&mut self, height: f64) -> Result<()> {
        if !self.is_profile() {
            return fail(
                "not_rectangle",
                "Extrude an independent, flat rectangle or polygon.",
            );
        }
        let height = length(height)?;
        self.size[2] = height;
        if let Some(flat) = self.wire_mesh.take() {
            let mut wire = Arc::unwrap_or_clone(flat);
            let stroke = wire.stroke_segments();
            wire.points.extend_from_within(..);
            let n = wire.points.len() / 2;
            for p in &mut wire.points[n..] {
                p[2] = height;
            }
            // Extrusion only raises the top. The local XY extrema are unchanged.
            wire.bounds[1][2] = height;
            let mut raised = WireMesh::prism(
                wire.points,
                wire.bounds,
                wire.faces.into_owned().pop().expect("profile"),
                wire.holes.pop().unwrap_or_default(),
                wire.pieces,
                None,
            );
            if let Some(radial) = wire.radial {
                raised.radial = Some(Radial { height, ..radial });
                raised.edge_roles = [1, 2, 0].repeat(n);
            }
            self.wire_mesh = Some(Arc::new(raised));
            if let Some(segments) = stroke {
                self.tag_stroke(segments)?;
            }
        }
        Ok(())
    }

    pub fn surface(
        &self,
        holed: &mut std::collections::HashMap<u32, super::analysis::HoledFace>,
    ) -> PolyMesh {
        if let Some(wire) = &self.wire_mesh {
            let mut mesh = PolyMesh::new();
            for p in &wire.points {
                mesh.add_vert(Vec3::from_array(*p));
            }
            for (index, face) in wire.faces.iter().enumerate() {
                let source = (index + 1) as u32;
                let inner = wire.holes_at(index);
                if inner.is_empty() {
                    mesh.add_face(face.clone(), source, None);
                } else {
                    let n = wire.points.len() / 2;
                    let closed = self.size[2] > 0.;
                    let pieces = wire
                        .explicit
                        .as_ref()
                        .map_or(&wire.pieces, |g| &g.pieces[&index]);
                    let triangles = pieces.iter().map(|tri| {
                        let [a, b, c] = tri.map(|i| i as usize);
                        if !closed {
                            [a, b, c]
                        } else if index == 0 {
                            [a, c, b]
                        } else {
                            [a + n, b + n, c + n]
                        }
                    });
                    let data = super::analysis::add_holed_face(
                        &mut mesh,
                        source,
                        face.iter().copied(),
                        inner.len(),
                        triangles,
                    );
                    holed.insert(source, data);
                }
            }
            return mesh;
        }
        let [x, y, z] = self.size;
        if z > 0. {
            let mut mesh = primitives::make_box(x, y, z, 1);
            mesh.translate(Vec3::new(x * 0.5, y * 0.5, z * 0.5));
            return mesh;
        }
        let mut mesh = PolyMesh::new();
        for point in [[0., 0., 0.], [x, 0., 0.], [x, y, 0.], [0., y, 0.]] {
            mesh.add_vert(Vec3::from_array(point));
        }
        mesh.add_face(vec![0, 1, 2, 3], 1, Some("top"));
        mesh
    }

    // The incidence of each unit primitive is invariant under positive scaling.
    // Never allocate the upstream mesh per object just to emit the same indices.
    fn template(&self) -> &'static Template {
        static RECTANGLE: OnceLock<Template> = OnceLock::new();
        static CUBOID: OnceLock<Template> = OnceLock::new();
        let (cache, z) = if self.size[2] == 0. {
            (&RECTANGLE, 0.)
        } else {
            (&CUBOID, 1.)
        };
        cache.get_or_init(|| {
            Template::from_surface(
                Self {
                    size: [1., 1., z],
                    wire_mesh: None,
                    edits: None,
                }
                .surface(&mut std::collections::HashMap::new()),
            )
        })
    }

    pub(super) fn shared_wire(&self) -> Arc<WireMesh> {
        self.wire_mesh
            .clone()
            .unwrap_or_else(|| Arc::new(self.wire().into_owned()))
    }

    pub(super) fn wire(&self) -> Cow<'_, WireMesh> {
        if let Some(wire) = &self.wire_mesh {
            return Cow::Borrowed(wire);
        }
        let t = self.template();
        Cow::Owned(WireMesh {
            bounds: [[0.; 3], self.size],
            points: t
                .points
                .iter()
                .map(|p| std::array::from_fn(|i| p[i] * self.size[i]))
                .collect(),
            edges: Cow::Borrowed(&t.edges),
            faces: Cow::Borrowed(&t.faces),
            cylinder: None,
            radial: None,
            edge_roles: Vec::new(),
            explicit: None,
            projections: Default::default(),
            holes: Vec::new(),
            pieces: Vec::new(),
        })
    }

    pub fn local(&self) -> Measurement {
        if let Some(w) = &self.wire_mesh {
            return Measurement {
                vertices: w.points.len(),
                edges: w.edges.len(),
                faces: w.faces.len(),
                bounds: w.bounds,
            };
        }
        let t = self.template();
        Measurement {
            vertices: t.points.len(),
            edges: t.edges.len(),
            faces: t.faces.len(),
            bounds: [[0.; 3], self.size],
        }
    }
}

pub(super) fn empty_measurement() -> Measurement {
    Measurement {
        vertices: 0,
        edges: 0,
        faces: 0,
        bounds: [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]],
    }
}

pub(super) fn accumulate(total: &mut Measurement, row: Measurement) -> Result<()> {
    for (value, amount) in [
        (&mut total.vertices, row.vertices),
        (&mut total.edges, row.edges),
        (&mut total.faces, row.faces),
    ] {
        *value = value.checked_add(amount).ok_or_else(|| {
            formo_api::Failure::new("limit", "The selected geometry has too many elements.")
        })?;
    }
    for point in row.bounds {
        crate::include_position(&mut total.bounds, point);
    }
    Ok(())
}

pub fn translate(old: Point, delta: Point) -> Result<Point> {
    translate_checked(old, delta, 0.)
}

pub(super) fn translate_checked(old: Point, delta: Point, roundoff: f64) -> Result<Point> {
    let next = point(std::array::from_fn(|i| old[i] + delta[i]))?;
    if (0..3).any(|i| delta[i].abs() > roundoff && old[i] == next[i]) {
        return fail(
            "precision",
            "At this location the requested movement is below model precision.",
        );
    }
    Ok(next)
}
