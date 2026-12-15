// SPDX-License-Identifier: GPL-3.0-or-later
//! Serialize a fresh, attachment-free scene directly into the IGZ byte buffer.
//! Keep the previous field order and JSON number types, including integer
//! identity-matrix entries and floating-point translations.
use super::{geometry::Point, Creation, Material};
use serde::{Serialize, Serializer};
use serde_json::json;

pub(super) fn encode(id: &str, objects: &[Creation], materials: &[Material]) -> Vec<u8> {
    #[derive(Serialize)]
    struct File<'a, G, M, P> {
        app_version: &'static str,
        igz_format: u8,
        scene: Scene<'a, G, M, P>,
    }
    #[derive(Serialize)]
    struct Scene<'a, G, M, P> {
        edges: [(); 0],
        faces: [(); 0],
        groups: G,
        ifc_namespace: &'a str,
        materials: M,
        protos: P,
    }
    let groups = objects
        .iter()
        .enumerate()
        .map(|(proto, Creation { object, mesh })| {
            let [x, y, z] = object.translation.unwrap_or_default();
            let mut group = json!({
                "uid":object.id,"name":object.name,"component":false,"proto":proto,
                "xform":[1,0,0,0,0,1,0,0,0,0,1,0,x,y,z,1]
            });
            if let Some(name) = &object.material {
                let mut paint = json!({"mat":name});
                if let Some(m) = materials.iter().find(|m| &m.name == name) {
                    paint["color"] = json!(color(m));
                }
                group["material"] = paint;
            }
            if let Some(c) = mesh.source() {
                group["ext"] = json!({"formo.cylinder.v1":c});
            }
            group
        });
    let doc = File {
        app_version: env!("CARGO_PKG_VERSION"),
        igz_format: 1,
        scene: Scene {
            edges: [],
            faces: [],
            groups: Rows(groups),
            ifc_namespace: id,
            materials: Rows(
                materials
                    .iter()
                    .map(|m| json!({"color":color(m),"name":m.name})),
            ),
            protos: Rows(
                objects
                    .iter()
                    .enumerate()
                    .map(|(i, record)| Proto(i, record)),
            ),
        },
    };
    serde_json::to_vec(&doc).expect("finite native geometry")
}

fn color(m: &Material) -> Option<Point> {
    m.rgb.map(|rgb| rgb.map(|v| f64::from(v) / 255.))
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

struct Proto<'a>(usize, &'a Creation);

#[derive(Serialize)]
struct Edge {
    a: Point,
    b: Point,
    #[serde(skip_serializing_if = "Option::is_none")]
    curve: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    soft: Option<bool>,
}

#[derive(Serialize)]
struct Face<V> {
    vertices: V,
}

impl Serialize for Proto<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mesh = self.1.mesh.wire();
        let edges = mesh.edges.iter().enumerate().map(|(i, &[a, b])| {
            let role = mesh.edge_roles.get(i);
            Edge {
                a: mesh.points[a],
                b: mesh.points[b],
                curve: role
                    .filter(|&&r| r != 0)
                    .map(|&r| 2 * self.0 + usize::from(r)),
                soft: (role == Some(&0)).then_some(true),
            }
        });
        let points = &mesh.points;
        let faces = mesh.faces.iter().map(|indices| Face {
            vertices: Rows(indices.iter().map(|&i| points[i])),
        });
        let mut block = s.serialize_struct("Proto", 2)?;
        block.serialize_field("edges", &Rows(edges))?;
        block.serialize_field("faces", &Rows(faces))?;
        block.end()
    }
}
