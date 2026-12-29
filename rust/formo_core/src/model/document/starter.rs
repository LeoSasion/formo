// SPDX-License-Identifier: GPL-3.0-or-later
//! Read only the bundled, single-mesh starter archives. These are not
//! projects. Never apply their display partitions to ordinary FM or IGZ input.
use super::{topology, unsupported, Back, File, Group, Palette, MAX_JSON};
use crate::facegeom::{self, Hypot, V3};
use crate::model::{
    batch::Batch,
    explicit,
    geometry::{precise_point, Point},
    linework, resource_zip, Document, RequestControl, Result,
};
use formo_api::{FaceAttributes, MeshAttributes, Step, Unit};
use sculta_core::math::Vec3;
use std::{collections::HashSet, io::Cursor};
use zip::ZipArchive;

fn read(bytes: &[u8]) -> Result<Group> {
    if bytes.len() > MAX_JSON {
        return Err(unsupported());
    }
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| unsupported())?;
    if zip.len() != 1 || zip.offset() != 0 || zip.has_duplicate_names() {
        return Err(unsupported());
    }
    let data = resource_zip::read_limited(&mut zip, "document.json", MAX_JSON)?;
    let file: File = serde_json::from_slice(&data).map_err(|_| unsupported())?;
    let mut scene = file.scene;
    if file.igz_format != 1
        || file.app_version != "0.5.3"
        || file.layout.is_some()
        || !scene.edges.is_empty()
        || !scene.faces.is_empty()
        || scene.groups.len() != 1
        || scene._views.is_some()
        || scene._camera.is_some()
        || scene._display.is_some()
    {
        return Err(unsupported());
    }
    let group = scene.groups.pop().unwrap();
    if group.billboard
        || group.ext.is_some()
        || group.faces.is_empty()
        || group.faces.iter().any(|f| {
            !f.holes.is_empty()
                || f.texture.is_some()
                || !matches!(f.back, Some(Back::Mirror(true)))
                || f.color.is_none()
        })
    {
        return Err(unsupported());
    }
    Ok(group)
}

fn pair(a: usize, b: usize) -> [usize; 2] {
    [a.min(b), a.max(b)]
}

// A zero-area fan tail can lie on a straight subdivided boundary. Recover
// the original directed chain in the preceding triangle, never drop a vertex.
fn partitions(ring: &[usize], pos: &[V3], points: &[Point]) -> Result<Vec<Vec<usize>>> {
    let (origin, normal, _) = explicit::plane(points, ring)?;
    if ring
        .iter()
        .all(|&i| (Vec3::from_array(points[i]) - origin).dot(normal).abs() <= 1e-4)
    {
        return Ok(vec![ring.to_vec()]);
    }
    let indices: Vec<_> = ring.iter().map(|&i| i as u32).collect();
    let h = Hypot::Msvc;
    let n = facegeom::loop_normal(ring.iter().map(|&i| pos[i]), h);
    let pieces = facegeom::triangles(pos, &[&indices], n, h);
    let tris = pieces.as_slice();
    if !crate::model::analysis::intact(&[&indices], tris) {
        return Err(unsupported());
    }
    let mut faces: Vec<Vec<usize>> = Vec::new();
    for tri in tris {
        let [a, b, c] = tri.map(|v| v as usize);
        let [x, y, z] = [a, b, c].map(|i| Vec3::from_array(points[i]));
        let cross = (y - x).cross(z - x);
        if cross.dot(cross) == 0. && (z - x).dot(z - y) < 0. {
            let previous = faces.last_mut().ok_or_else(unsupported)?;
            if previous.first() != Some(&a) || previous.last() != Some(&b) {
                return Err(unsupported());
            }
            previous.push(c);
        } else if cross.dot(normal) > 0. {
            faces.push(vec![a, b, c]);
        } else {
            return Err(unsupported());
        }
    }
    Ok(faces)
}

pub(in crate::model::document) fn source(bytes: &[u8], name: String) -> Result<Document> {
    let group = read(bytes)?;
    let mut mesh = topology(&group.edges, &group.faces)?;
    if mesh.points.len() > linework::MAX_ITEMS {
        return Err(unsupported());
    }
    let mut edges: HashSet<_> = mesh.edges.iter().map(|&[a, b]| pair(a, b)).collect();
    let mut attrs = MeshAttributes::default();
    let mut palette = Palette::default();
    let mut source = Document::default();
    let control = RequestControl::default();
    let mut batch = Batch::new(&source, Unit::M, false, &control);
    let pos: Vec<_> = mesh
        .points
        .iter()
        .map(|&[x, y, z]| V3(x as f32, y as f32, z as f32))
        .collect();
    for (f, loops) in group.faces.iter().zip(std::mem::take(&mut mesh.faces)) {
        let rgb = f.color.ok_or_else(unsupported)?;
        if !rgb.iter().all(|v| (0.0..=1.).contains(v)) {
            return Err(unsupported());
        }
        let paint = palette.paint(&mut batch, crate::paint::rgb8(rgb))?;
        let ring = &loops[0];
        if !(3..=512).contains(&ring.len())
            || ring.iter().collect::<HashSet<_>>().len() != ring.len()
        {
            return Err(unsupported());
        }
        let boundary: HashSet<_> = ring
            .iter()
            .zip(ring.iter().cycle().skip(1))
            .map(|(&a, &b)| pair(a, b))
            .collect();
        let mut diagonals = HashSet::new();
        for face in partitions(ring, &pos, &mesh.points)? {
            if mesh.faces.len() >= linework::MAX_ITEMS {
                return Err(unsupported());
            }
            for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
                let key = pair(a, b);
                if !boundary.contains(&key) && diagonals.insert(key) {
                    if !edges.insert(key) || mesh.edges.len() >= linework::MAX_ITEMS {
                        return Err(unsupported());
                    }
                    mesh.soft.push(mesh.edges.len());
                    mesh.edges.push([a, b]);
                }
            }
            attrs.faces.push(FaceAttributes {
                face: mesh.faces.len(),
                material: Some(paint.clone()),
                double_sided: true,
                ..Default::default()
            });
            mesh.faces.push(vec![face]);
        }
    }
    // PlaceGroupTool holds the bottom centre, not the library file origin.
    let base: [f64; 3] = std::array::from_fn(|i| {
        let lo = mesh
            .points
            .iter()
            .map(|p| p[i])
            .fold(f64::INFINITY, f64::min);
        let hi = mesh
            .points
            .iter()
            .map(|p| p[i])
            .fold(f64::NEG_INFINITY, f64::max);
        if i == 2 {
            lo
        } else {
            lo + (hi - lo) * 0.5
        }
    });
    for p in &mut mesh.points {
        *p = precise_point(
            std::array::from_fn(|i| p[i] - base[i]),
            "Check the starter component origin.",
        )?;
    }
    batch.step(
        Step::BuildMesh {
            alias: Some("starter".into()),
            name: Some(name),
            origin: [0.; 3],
            mesh,
            attributes: attrs,
        },
        None,
    )?;
    batch.step(
        Step::MakeComponent {
            target: formo_api::Target::Ref {
                alias: "starter".into(),
            },
        },
        None,
    )?;
    let (patch, _) = batch.finish();
    source.stage(patch, true)?;
    Ok(source)
}
