// SPDX-License-Identifier: GPL-3.0-or-later
//! A borrowed, serializable snapshot for both files and in-memory IGZ.
//! Keep the previous field order and JSON number types, including integral
//! matrix entries and floating-point translations.
use super::{geometry::Point, Creation, Mesh, Palette};
use formo_api::Layer;
use serde::{Serialize, Serializer};
use std::collections::HashMap;

// Older readers store placement columns as f32. Opening an oblique
// matrix there can silently detach dimension endpoints on a subsequent
// save. Use the existing version gate only when f64 columns are needed.
pub(super) const RIGID_FORMAT: u8 = 4;

pub(super) struct Presentation<'a> {
    pub workbench: Option<&'a super::fm_input::Workbench>,
    pub view: &'a super::fm_input::FileView,
}

pub(super) fn snapshot<'a>(
    ctx: &'a super::Context,
    tree: &'a super::hierarchy::FileTree<'a>,
    materials: &'a Palette,
    layers: &'a [Layer],
    dimensions: &'a [super::dimensions::Dimension],
    plugin_data: &'a super::data::Records,
    presentation: Presentation<'a>,
) -> impl Serialize + 'a {
    #[derive(Serialize)]
    struct File<'a, G, M, P> {
        app_version: &'a str,
        igz_format: u8,
        #[serde(skip_serializing_if = "Option::is_none")]
        layout: Option<&'static str>,
        scene: Scene<'a, G, M, P>,
    }
    #[derive(Serialize)]
    struct Scene<'a, G, M, P> {
        #[serde(skip_serializing_if = "Option::is_none")]
        active_layer: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        camera: Option<&'a super::fm_input::Camera>,
        #[serde(skip_serializing_if = "Option::is_none")]
        dimension_style: Option<&'a super::fm_input::DimensionStyle>,
        #[serde(skip_serializing_if = "<[super::dimensions::Dimension]>::is_empty")]
        dimensions: &'a [super::dimensions::Dimension],
        edges: [(); 0],
        faces: [(); 0],
        #[serde(skip_serializing_if = "Option::is_none")]
        groups: Option<G>,
        ifc_namespace: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        layers: Option<Vec<LayerName<'a>>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        materials: Option<M>,
        #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        plugin_data: &'a super::data::Records,
        #[serde(skip_serializing_if = "Option::is_none")]
        protos: Option<P>,
        #[serde(skip_serializing_if = "Option::is_none")]
        units: Option<&'a super::fm_input::Units>,
        #[serde(skip_serializing_if = "Option::is_none")]
        views: Option<&'a super::fm_input::Views>,
    }
    #[derive(Serialize)]
    struct LayerName<'a> {
        #[serde(skip_serializing_if = "Option::is_none")]
        locked: Option<bool>,
        name: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        visible: Option<bool>,
    }
    type SignedPlacement = (
        i8,
        i8,
        i8,
        i8,
        i8,
        i8,
        i8,
        i8,
        i8,
        i8,
        i8,
        i8,
        f64,
        f64,
        f64,
        i8,
    );
    #[derive(Serialize)]
    #[serde(untagged)]
    enum Placement {
        Signed(SignedPlacement),
        Rigid([f64; 16]),
    }
    #[derive(Serialize)]
    struct Group<'a> {
        #[serde(skip_serializing_if = "Vec::is_empty")]
        children: Vec<Group<'a>>,
        component: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        ext: Option<Extension<'a>>,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        hidden: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        layer: Option<&'a str>,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        locked: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        material: Option<Paint<'a>>,
        name: &'a str,
        proto: usize,
        uid: &'a str,
        xform: Placement,
    }
    #[derive(Serialize)]
    struct PaletteEntry<'a> {
        color: Point,
        name: &'a str,
    }
    #[derive(Serialize)]
    #[serde(untagged)]
    enum Extension<'a> {
        Cylinder {
            #[serde(rename = "formo.cylinder.v1")]
            cylinder: Source,
        },
        MeshRef {
            #[serde(rename = "formo.mesh.v1")]
            mesh: u8,
            #[serde(rename = "formo.topology.ref.v1")]
            reference: usize,
        },
        Mesh {
            #[serde(rename = "formo.mesh.v1")]
            mesh: u8,
            #[serde(rename = "formo.topology.v1", skip_serializing_if = "<[_]>::is_empty")]
            history: &'a [formo_api::TopologyChange],
        },
    }
    #[derive(Serialize)]
    struct Source {
        height: f64,
        radius: f64,
        segments: u32,
    }
    // A definition always precedes its siblings in depth-first file order.
    // An empty container definition consumes an index just like any other.
    #[derive(Clone)]
    struct Groups<'a> {
        tree: &'a super::hierarchy::FileTree<'a>,
        shared: HashMap<&'a str, (usize, Option<&'a Mesh>)>,
        materials: &'a Palette,
        next: usize,
    }
    impl<'a> Groups<'a> {
        fn group(&mut self, entry: &'a Creation) -> Group<'a> {
            let object = &entry.object;
            let source = entry.source_id();
            let first = self.tree.defines(entry);
            let (proto, mesh) = if first {
                let proto = self.next;
                self.next += 1;
                let mesh = entry.mesh.as_ref();
                if source.is_some() {
                    self.shared.insert(object.id.as_str(), (proto, mesh));
                }
                (proto, mesh)
            } else {
                let key = source.expect("instance owner");
                // Only the first handle in the other scope has to look
                // through the file alias. Its peers use the same direct
                // lookup as a component shared entirely within one scope.
                if entry.defines_mesh() {
                    let prior = self.shared[self.tree.owner(key)];
                    self.shared.insert(key, prior);
                    prior
                } else {
                    self.shared[key]
                }
            };
            let pose = entry.pose();
            let [x, y, z] = pose.origin;
            let rows = pose.orientation.rows();
            let xform = if let Some([[a, b, c], [d, e, f], [g, h, i]]) = rows.signed() {
                Placement::Signed((a, d, g, 0, b, e, h, 0, c, f, i, 0, x, y, z, 1))
            } else {
                let [[a, b, c], [d, e, f], [g, h, i]] = rows.0;
                Placement::Rigid([a, d, g, 0., b, e, h, 0., c, f, i, 0., x, y, z, 1.])
            };
            Group {
                children: entry
                    .children()
                    .iter()
                    .map(|child| self.group(child))
                    .collect(),
                component: source.is_some(),
                ext: mesh.and_then(|m| {
                    if m.is_explicit() {
                        let history = m.history().map_or(&[][..], |trail| trail.as_slice());
                        return Some(
                            if !first && !history.is_empty() && !self.tree.repeated_history {
                                Extension::MeshRef {
                                    mesh: 1,
                                    reference: proto,
                                }
                            } else {
                                Extension::Mesh { mesh: 1, history }
                            },
                        );
                    }
                    m.source().map(|c| Extension::Cylinder {
                        cylinder: Source {
                            height: c.height,
                            radius: c.radius,
                            segments: c.segments,
                        },
                    })
                }),
                hidden: object.hidden,
                layer: object.layer.as_deref(),
                locked: object.locked,
                material: object
                    .material
                    .as_deref()
                    .map(|mat| paint(self.materials, mat)),
                name: &object.name,
                proto,
                uid: &object.id,
                xform,
            }
        }
    }
    let objects = tree.roots;
    let mut writer = Groups {
        tree,
        materials,
        shared: HashMap::new(),
        next: 0,
    };
    let groups = objects.iter().map(move |entry| writer.group(entry));
    let Presentation { workbench, view } = presentation;
    let plain = workbench.is_some_and(|m| m.plain);
    let include_groups = workbench.is_none() || !objects.is_empty();
    // Preserve workbench rim IDs by definition. For newly forked or added
    // cylinders allocate unused numbers, including when the source IDs are
    // sparse or very large. Native files retain their original numbering.
    let mut fresh = 1_u64..;
    let mut reserved = None;
    let protos = super::hierarchy::walk(objects)
        .filter(|c| tree.defines(c))
        .enumerate()
        .map(move |(i, c)| {
            let mesh = c.mesh.as_ref();
            let mut rims = [2 * i as u64 + 1, 2 * i as u64 + 2];
            if let Some(meta) = workbench.filter(|_| mesh.and_then(Mesh::source).is_some()) {
                rims = meta
                    .rims
                    .get(tree.curve_source(&c.object.id))
                    .copied()
                    .unwrap_or_else(|| {
                        let used = reserved.get_or_insert_with(|| {
                            meta.rims
                                .values()
                                .flatten()
                                .copied()
                                .collect::<std::collections::HashSet<_>>()
                        });
                        std::array::from_fn(|_| {
                            fresh
                                .find(|n| !used.contains(n))
                                .expect("available curve ID")
                        })
                    });
            }
            Proto(rims, mesh, materials)
        });
    File {
        app_version: workbench.map_or(env!("CARGO_PKG_VERSION"), |m| &m.version),
        igz_format: if super::hierarchy::walk(objects)
            .any(|entry| !entry.pose().orientation.aligned())
        {
            RIGID_FORMAT
        } else {
            1
        },
        layout: plain.then_some("plain-json"),
        scene: Scene {
            active_layer: ctx.active_layer.as_deref(),
            dimension_style: workbench.map(|m| &m.style),
            dimensions,
            camera: view.camera.as_deref(),
            views: view.views.as_deref(),
            units: workbench.and_then(|m| m.units.as_ref()),
            edges: [],
            faces: [],
            groups: include_groups.then_some(Rows(groups)),
            ifc_namespace: &ctx.namespace,
            // Omit the implicit Layer 0 for byte-identical legacy snapshots.
            layers: (layers.len() > 1 || layers.first().is_some_and(|l| !l.writable())).then(
                || {
                    layers
                        .iter()
                        .map(|l| LayerName {
                            locked: l.locked.then_some(true),
                            name: &l.name,
                            visible: (!l.visible).then_some(false),
                        })
                        .collect()
                },
            ),
            materials: (!materials.is_empty()
                || !workbench.is_some_and(|m| m.omit_empty_materials))
            .then(|| {
                Rows(
                    materials
                        .iter()
                        .map(|(name, &color)| PaletteEntry { color, name }),
                )
            }),
            plugin_data,
            protos: include_groups.then_some(Rows(protos)),
        },
    }
}

/// The iterators hold slices, never a cloned scene. Serde borrows the
/// iterator wrapper, so serialize a new cursor over the same records.
struct Rows<I>(I);

impl<I: Iterator + Clone> Serialize for Rows<I>
where
    I::Item: Serialize,
{
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.0.clone())
    }
}

struct Proto<'a>([u64; 2], Option<&'a Mesh>, &'a Palette);

#[derive(Serialize)]
struct Paint<'a> {
    color: Point,
    mat: &'a str,
}

fn paint<'a>(palette: &Palette, mat: &'a str) -> Paint<'a> {
    Paint {
        color: palette[mat],
        mat,
    }
}

#[derive(Serialize)]
struct Edge<'a> {
    a: Point,
    b: Point,
    #[serde(skip_serializing_if = "Option::is_none")]
    curve: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hidden: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    layer: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    material: Option<Paint<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    soft: Option<bool>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Back<'a> {
    Mirror(bool),
    Material(Paint<'a>),
}

#[derive(Serialize)]
struct Face<'a, V, H> {
    #[serde(skip_serializing_if = "Option::is_none")]
    back: Option<Back<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<Point>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hidden: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    layer: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mat: Option<&'a str>,
    vertices: V,
    #[serde(skip_serializing_if = "Option::is_none")]
    holes: Option<H>,
}

impl Serialize for Proto<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let Some(mesh) = self.1 else {
            let mut block = s.serialize_struct("Proto", 2)?;
            block.serialize_field("edges", &[] as &[Edge])?;
            block.serialize_field("faces", &[] as &[u8])?;
            return block.end();
        };
        // The graph owns sorted sparse names. Expand stamps from the
        // current palette exactly once per file definition, including forks.
        let attrs = mesh.attributes();
        let mut edge_attrs = attrs.into_iter().flat_map(|a| &a.edges).peekable();
        let mut face_attrs = attrs.into_iter().flat_map(|a| &a.faces).peekable();
        let wire = mesh.wire();
        let mesh = &*wire;
        let edges = mesh.edges.iter().enumerate().map(move |(i, &[a, b])| {
            let role = mesh.edge_roles.get(i);
            let attr = edge_attrs.next_if(|a| a.edge == i);
            Edge {
                a: mesh.points[a],
                b: mesh.points[b],
                curve: role
                    .filter(|&&r| r != 0)
                    .map(|&r| self.0[usize::from(r - 1)]),
                hidden: (mesh.flags(i) & 2 != 0).then_some(true),
                layer: attr.and_then(|a| a.layer.as_deref()),
                material: attr
                    .and_then(|a| a.material.as_deref())
                    .map(|mat| paint(self.2, mat)),
                soft: (mesh.flags(i) & 1 != 0).then_some(true),
            }
        });
        let points = &mesh.points;
        let faces = mesh.faces.iter().enumerate().map(move |(index, indices)| {
            let inner = mesh.holes_at(index);
            let attr = face_attrs.next_if(|a| a.face == index);
            let mat = attr.and_then(|a| a.material.as_deref());
            Face {
                back: attr.and_then(|a| {
                    if a.double_sided {
                        Some(Back::Mirror(true))
                    } else {
                        a.back_material
                            .as_deref()
                            .map(|m| Back::Material(paint(self.2, m)))
                    }
                }),
                color: mat.map(|m| self.2[m]),
                hidden: attr.is_some_and(|a| a.hidden).then_some(true),
                layer: attr.and_then(|a| a.layer.as_deref()),
                mat,
                vertices: Rows(indices.iter().map(move |&i| points[i])),
                holes: (!inner.is_empty()).then(|| {
                    Rows(
                        inner
                            .iter()
                            .map(move |r| Rows(r.iter().map(move |&i| points[i]))),
                    )
                }),
            }
        });
        let mut block = s.serialize_struct("Proto", 2)?;
        block.serialize_field("edges", &Rows(edges))?;
        block.serialize_field("faces", &Rows(faces))?;
        block.end()
    }
}
