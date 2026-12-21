// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only, in-process drawing access for the owner of a native document.
//! Borrow the current graph. Keep immutable mesh handles for picking.
//! Guest plugins use the scoped public queries, never this host interface.

use super::Document;
pub use crate::model::fm_input::{DimensionStyle, FileView, Units};
use crate::model::geometry::DISPLAY_TOLERANCE_M;
pub use crate::model::topology::{
    Divider, Dividers, EditControls, Opening, Panel, Rim, StrokeSight,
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
    let frame = crate::model::work_plane(formo_api::WorkPlane {
        normal,
        x_hint: None,
    })?;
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
/// and pane locks, including the indented workbench encoding.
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
    pub id: &'a str,
    wire: Arc<WireMesh>,
    pub triangles: Arc<[Triangle]>,
    pub attributes: Option<&'a MeshAttributes>,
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
    wire: Arc<WireMesh>,
    triangles: Arc<[Triangle]>,
    placement: Placement,
}

/// Original edge strokes incident to a linked edit. A true flag means that
/// endpoint follows the cursor. The owner still validates the actual move.
pub struct LinkedOutline {
    pub element: formo_api::Element,
    pub segments: Vec<([[f64; 3]; 2], [bool; 2])>,
    pub faces: Vec<usize>,
}

impl PickSource {
    /// Resolve one hit in this immutable drawing. Never treat a triangulation
    /// index or the raw order of a compact prism as an editable vertex.
    pub fn linked_outline(
        &self,
        element: formo_api::Element,
        endpoint: Option<usize>,
    ) -> Option<LinkedOutline> {
        use formo_api::{Element, ElementKind as Kind};
        let wire = &self.wire;
        let mut picked = vec![false; wire.points.len()];
        let mut element = element;
        let loops = |face: usize| {
            wire.faces[face]
                .iter()
                .chain(wire.holes_at(face).iter().flatten())
        };
        match element.kind {
            Kind::Edge => {
                let pair = wire.edges.get(element.index)?;
                if let Some(end) = endpoint {
                    let v = *pair.get(end)?;
                    picked[v] = true;
                    let order = crate::model::profile::first_use(wire)?;
                    element = Element {
                        kind: Kind::Vertex,
                        index: order.iter().position(|&u| u == v)?,
                    };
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
        let mut segments = Vec::new();
        for (e, pair) in wire.edges.iter().enumerate() {
            let moving = pair.map(|v| picked[v]);
            if moving.contains(&true) {
                if wire.flags(e) & 3 != 0 {
                    return None;
                }
                segments.push((self.edge(e)?, moving));
            }
        }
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
            element,
            segments,
            faces,
        })
    }

    /// Cheap menu filter. Validate connectivity, visibility and planarity
    /// in the transaction that actually requests the face.
    pub fn wire_candidate(&self) -> bool {
        self.wire.faces.is_empty() && self.wire.edges.len() >= 3
    }

    /// Bounds of the complete definition in its own axes, including loose
    /// edges. Callers draw handles from this snapshot, never from triangles.
    pub fn local_box(&self) -> (&Placement, [[f64; 3]; 2]) {
        (&self.placement, self.wire.bounds)
    }

    pub fn edge(&self, index: usize) -> Option<[[f64; 3]; 2]> {
        let ends = self.wire.edges.get(index)?;
        Some(ends.map(|i| self.placement.transform_point(self.wire.points[i])))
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
            self.placement.frame.apply(normal.to_array()),
        ])
    }
}

impl Definition<'_> {
    pub fn pick_source(&self, placement: &Placement) -> PickSource {
        PickSource {
            wire: self.wire.clone(),
            triangles: self.triangles.clone(),
            placement: placement.clone(),
        }
    }

    pub fn points(&self) -> &[[f64; 3]] {
        &self.wire.points
    }

    pub fn edges(&self) -> &[[usize; 2]] {
        &self.wire.edges
    }

    pub fn soft(&self, edge: usize) -> bool {
        self.wire.flags(edge) & 1 != 0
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
        crate::model::topology::isolated(
            self.face_count(),
            self.edges().len(),
            self.face_loops(0).map(<[usize]>::len),
        )
    }

    /// Reflect the definition-wide layer gate in the viewport. The write
    /// still checks grants and the current layer state in the transaction.
    pub fn editable_layers(&self, allowed: impl Fn(&str) -> bool) -> bool {
        use crate::model::attributes::{assigned_layers, uses_default_layer};
        let Some(table) = self.attributes else {
            return allowed(DEFAULT_LAYER);
        };
        (allowed(DEFAULT_LAYER)
            || !uses_default_layer(table, self.face_count() + self.edges().len()))
            && assigned_layers(table).all(allowed)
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
    pub object: &'a Object,
    pub parent: Option<&'a str>,
    pub root: &'a str,
    pub depth: usize,
    pub world: Placement,
    pub mirrored: bool,
    pub material: Option<&'a str>,
    pub visible: bool,
    pub editable: bool,
    /// A group may have both local geometry and children.
    pub component: bool,
    pub definition: Option<usize>,
    pub bounds: Option<[[f64; 3]; 2]>,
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
        (line, distance)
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
    pub history: History,
    pub units: Option<&'a Units>,
    pub dimension_style: Option<&'a DimensionStyle>,
    pub definitions: Vec<Definition<'a>>,
    pub items: Vec<Item<'a>>,
    pub layers: &'a [Layer],
    pub active_layer: &'a str,
    pub materials: Vec<Swatch<'a>>,
    pub dimensions: Vec<DimensionLine>,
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
    fn definition<'a>(&mut self, id: &'a str, mesh: &'a Mesh) -> Result<Definition<'a>> {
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
        let local_height = mesh.is_solid().then_some(wire.bounds[1][2]);
        Ok(Definition {
            id,
            wire,
            triangles,
            attributes: mesh.attributes(),
            profile: mesh.is_profile(),
            local_height,
        })
    }
}

struct Tree<'a> {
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
        let visible = !object.hidden && ancestor.is_none_or(|p| p.visible);
        let layer = self
            .layers
            .get(object.layer.as_deref().unwrap_or(DEFAULT_LAYER))
            .ok_or_else(invalid)?;
        let visible = visible && layer.visible;
        let editable =
            visible && !object.locked && !layer.locked && ancestor.is_none_or(|p| p.editable);
        let owner = self.file.owner(node.source_id().unwrap_or(&object.id));
        let (definition, bounds) = if let Some(&(index, mesh)) = self.owners.get(owner) {
            let placement = world.placed(mesh.extent())?;
            (Some(index), Some(placement.bounds))
        } else if node.container.is_some() && node.mesh.is_none() {
            (None, None)
        } else {
            return Err(invalid());
        };
        let index = self.items.len();
        self.items.push(Item {
            object,
            root,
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

    fn checked_drawing(&self, window: &Window) -> Result<Drawing<'_>> {
        crate::model::dimensions::check_labels(&self.dimensions)?;
        let mut cache = window.cache.lock().map_err(|_| invalid())?;
        let drawing = self.drawing(&mut cache)?;
        let mut remaining = window.limits;
        let capacity = || {
            Failure::new(
                "display_limit",
                "The expanded drawing exceeds the desktop capacity.",
            )
        };
        if drawing.items.len() > remaining.placements {
            return Err(capacity());
        }
        // Tree::visit emits parents first. Hidden subtrees have no visible
        // descendants. Keep just one unrounded placement per active depth.
        let mut path: Vec<Placement> = Vec::new();
        for item in drawing.items.iter().filter(|i| i.visible) {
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
                mesh.points().iter().copied(),
            ) {
                return Err(Failure::new(
                    "display_precision",
                    "Use a local origin. A displayed vertex would move by 0.05 mm or more.",
                ));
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
        let file = FileTree::new(&self.objects, &self.index, &self.shared);
        let mut owners = HashMap::new();
        let mut definitions = Vec::new();
        for node in hierarchy::walk(&self.objects) {
            if let Some(mesh) = node.mesh.as_ref().filter(|_| file.defines(node)) {
                let id = node.object.id.as_str();
                owners.insert(id, (definitions.len(), mesh));
                definitions.push(cache.definition(id, mesh)?);
            }
        }
        cache
            .entries
            .retain(|id, _| owners.contains_key(id.as_str()));
        let mut tree = Tree {
            file,
            owners,
            layers: self.layers.iter().map(|l| (l.name.as_str(), l)).collect(),
            items: Vec::with_capacity(self.objects.len()),
        };
        for root in &self.objects {
            tree.visit(root, None)?;
        }
        Ok(Drawing {
            history: self.history_state(),
            units: self.workbench.as_ref().and_then(|m| m.units.as_ref()),
            dimension_style: self.workbench.as_ref().map(|m| &m.style),
            definitions,
            items: tree.items,
            layers: &self.layers,
            active_layer: self.ctx.active_layer.as_deref().unwrap_or(DEFAULT_LAYER),
            materials: self
                .materials
                .iter()
                .map(|(name, &rgb)| Swatch::new(name, rgb))
                .collect(),
            dimensions: self.dimensions.iter().cloned().map(Into::into).collect(),
        })
    }
}
