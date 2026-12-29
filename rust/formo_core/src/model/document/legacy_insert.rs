// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only geometry sources for Insert Model. Never use this conversion to
//! open, recover or save an existing project. The original file stays intact.
#[path = "starter.rs"]
pub(super) mod starter;
use super::Document;
use crate::model::{
    batch::Batch,
    geometry::{precise_point, Point, DISPLAY_TOLERANCE_M},
    linework, resource_zip, RequestControl, Result, MAX_NATIVE_FILE_BYTES,
};
use formo_api::{FaceAttributes, Failure, MeshAttributes, MeshTopology, Step, TextureImage, Unit};
use serde::{de::IgnoredAny, Deserialize};
use std::{
    collections::{HashMap, HashSet},
    io::Cursor,
};
use zip::ZipArchive;

const MAX_JSON: usize = 4 * 1024 * 1024;
const MAX_IMAGE: usize = 16 * 1024 * 1024;
const MAX_ATTACHMENTS: usize = 64;

fn unsupported() -> Failure {
    Failure::new(
        "legacy_insert",
        "Cannot preserve all geometry, attachments or references in this model.",
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    app_version: String,
    igz_format: u8,
    layout: Option<String>,
    scene: Scene,
}

// Only presentation data excluded by the ordinary insertion contract is
// intentionally ignored. Reject other fields, including external links.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scene {
    edges: Vec<Edge>,
    faces: Vec<Face>,
    #[serde(default)]
    groups: Vec<Group>,
    #[serde(rename = "dimension_style")]
    _style: Option<IgnoredAny>,
    #[serde(rename = "saved_views")]
    _views: Option<IgnoredAny>,
    #[serde(rename = "camera")]
    _camera: Option<IgnoredAny>,
    #[serde(rename = "display_style")]
    _display: Option<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Group {
    name: Option<String>,
    uid: Option<String>,
    #[serde(default)]
    billboard: bool,
    ext: Option<Marker>,
    edges: Vec<Edge>,
    faces: Vec<Face>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Marker {
    scale_figure: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edge {
    a: Point,
    b: Point,
    #[serde(default)]
    soft: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Face {
    vertices: Vec<Point>,
    #[serde(default)]
    holes: Vec<Vec<Point>>,
    texture: Option<Picture>,
    color: Option<[f64; 3]>,
    back: Option<Back>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Back {
    Mirror(bool),
    Paint { color: Point },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Picture {
    embed: String,
    sw: f64,
    sh: f64,
}

// Anonymous Qt colours become named native paints. Image names share this
// namespace, but an image must never become the paint for an unrelated face.
#[derive(Default)]
struct Palette {
    names: HashSet<String>,
    colours: HashMap<[u8; 3], String>,
}

impl Palette {
    fn reserve(&mut self, label: &str) -> Result<String> {
        if self.names.len() >= formo_api::MAX_STEPS {
            return Err(unsupported());
        }
        if self.names.insert(label.to_owned()) {
            return Ok(label.to_owned());
        }
        for n in 2..=self.names.len() + 1 {
            let suffix = format!(" ({n})");
            let key = label.chars().take(120 - suffix.len()).collect::<String>() + &suffix;
            if self.names.insert(key.clone()) {
                return Ok(key);
            }
        }
        Err(unsupported())
    }

    fn paint(&mut self, batch: &mut Batch<'_, Document>, rgb: [u8; 3]) -> Result<String> {
        if let Some(name) = self.colours.get(&rgb) {
            return Ok(name.clone());
        }
        let name = self.reserve(&format!(
            "FORMO #{:02X}{:02X}{:02X}",
            rgb[0], rgb[1], rgb[2]
        ))?;
        batch.step(
            Step::DefineMaterial {
                name: name.clone(),
                rgb,
            },
            None,
        )?;
        self.colours.insert(rgb, name.clone());
        Ok(name)
    }

    fn attributes(
        &mut self,
        batch: &mut Batch<'_, Document>,
        faces: &[Face],
    ) -> Result<MeshAttributes> {
        // Ordinary insertions must preserve the exact channels. Only the
        // bundled asset conversion has an explicit colour rounding contract.
        let mut exact = |colour: Point| {
            let rgb = crate::paint::rgb8(colour);
            if crate::paint::normalized(rgb) != colour {
                return Err(unsupported());
            }
            self.paint(batch, rgb)
        };
        let mut attrs = MeshAttributes::default();
        for (face, row) in faces.iter().enumerate() {
            if row.color.is_none() && row.back.is_none() {
                continue;
            }
            let material = row.color.map(&mut exact).transpose()?;
            let (back_material, double_sided) = match row.back {
                None => (None, false),
                Some(Back::Mirror(true)) if material.is_some() => (None, true),
                Some(Back::Mirror(_)) => return Err(unsupported()),
                Some(Back::Paint { color }) => (Some(exact(color)?), false),
            };
            attrs.faces.push(FaceAttributes {
                face,
                material,
                back_material,
                double_sided,
                ..Default::default()
            });
        }
        Ok(attrs)
    }
}

fn topology(edges: &[Edge], faces: &[Face]) -> Result<MeshTopology> {
    if edges.is_empty() || edges.len().max(faces.len()) > linework::MAX_ITEMS {
        return Err(unsupported());
    }
    let mut mesh = MeshTopology::default();
    let mut indices = HashMap::new();
    let mut intervals = HashSet::new();
    let interval = |a: usize, b: usize| [a.min(b), a.max(b)];
    for e in edges {
        for p in [e.a, e.b] {
            precise_point(
                p,
                "Keep every original model endpoint within file precision.",
            )?;
        }
        let [a, b] = [e.a, e.b].map(|p| {
            *indices.entry(linework::key(p)).or_insert_with(|| {
                mesh.points.push(p);
                mesh.points.len() - 1
            })
        });
        if !intervals.insert(interval(a, b)) {
            return Err(unsupported());
        }
        if e.soft {
            mesh.soft.push(mesh.edges.len());
        }
        mesh.edges.push([a, b]);
    }
    // BuildMesh can add edges on purpose. A reader must never infer or
    // repair missing source boundaries, even at sub-weld distances.
    for face in faces {
        let mut loops = Vec::new();
        for points in std::iter::once(&face.vertices).chain(&face.holes) {
            let ring = points
                .iter()
                .map(|p| {
                    indices
                        .get(&linework::key(*p))
                        .copied()
                        .ok_or_else(unsupported)
                })
                .collect::<Result<Vec<_>>>()?;
            if ring.len() < 3
                || ring
                    .iter()
                    .zip(ring.iter().cycle().skip(1))
                    .any(|(&a, &b)| !intervals.contains(&interval(a, b)))
            {
                return Err(unsupported());
            }
            loops.push(ring);
        }
        mesh.faces.push(loops);
    }
    Ok(mesh)
}

fn figure(group: &Group) -> Result<(Point, &Picture)> {
    let [face] = group.faces.as_slice() else {
        return Err(unsupported());
    };
    let [a, b, c, d] = face.vertices.as_slice() else {
        return Err(unsupported());
    };
    let picture = face.texture.as_ref().ok_or_else(unsupported)?;
    let w = picture.sw;
    let h = picture.sh;
    if !face.holes.is_empty()
        || group.edges.len() != 4
        || a[1] != b[1]
        || a[2] != b[2]
        || b[0] <= a[0]
        || *c != [b[0], a[1], d[2]]
        || *d != [a[0], a[1], c[2]]
        || d[2] <= a[2]
        || (b[0] - a[0] - w).abs() >= 0.00005
        || (d[2] - a[2] - h).abs() >= 0.00005
    {
        return Err(unsupported());
    }
    let origin = precise_point(
        [a[0] + (b[0] - a[0]) / 2., a[1], a[2]],
        "Keep the picture base within file precision.",
    )?;
    // Check the cumulative error of the stored base, texture dimensions
    // and displayed corners against the original quad.
    for (p, x, z) in [
        (a, -w / 2., 0.),
        (b, w / 2., 0.),
        (c, w / 2., h),
        (d, -w / 2., h),
    ] {
        let world = [origin[0] + x, origin[1], origin[2] + z];
        let stored = precise_point(world, "Keep the picture corners within file precision.")?;
        for q in [world, stored] {
            if q.iter()
                .zip(p)
                .any(|(v, old)| (v - old).abs() >= DISPLAY_TOLERANCE_M)
            {
                return Err(unsupported());
            }
        }
    }
    Ok((origin, picture))
}

impl Document {
    /// Native FM first, then the supported legacy geometry subset. The
    /// decoder must return original pixels at the supplied physical size.
    pub fn from_insert_file(
        bytes: &[u8],
        mut decode: impl FnMut(&[u8], [f64; 2]) -> Option<TextureImage>,
    ) -> Result<Self> {
        if bytes.len() > MAX_NATIVE_FILE_BYTES {
            return Err(unsupported());
        }
        let mut archive = None;
        let unpacked;
        let input = if bytes.starts_with(b"PK\x03\x04") {
            let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| unsupported())?;
            if zip.len() > MAX_ATTACHMENTS + 1
                || zip.offset() != 0
                || zip.has_duplicate_names()
                || zip
                    .decompressed_size()
                    .is_none_or(|n| n > MAX_NATIVE_FILE_BYTES as u128)
                || zip.has_overlapping_entries().map_err(|_| unsupported())?
            {
                return Err(unsupported());
            }
            unpacked = resource_zip::read_limited(&mut zip, "document.json", MAX_JSON)
                .map_err(|_| unsupported())?;
            archive = Some(zip);
            &unpacked[..]
        } else {
            match Self::from_fm(bytes) {
                Ok(doc) => return Ok(doc),
                Err(e) if bytes.len() > MAX_JSON || e.code != "unsupported_document" => {
                    return Err(e)
                }
                Err(_) => bytes,
            }
        };
        let file: File = serde_json::from_slice(input).map_err(|_| unsupported())?;
        if file.app_version.len() > 32 || file.igz_format != if archive.is_some() { 2 } else { 1 } {
            return Err(unsupported());
        }
        let parts: Vec<_> = file.app_version.split('.').collect();
        if !(3..=4).contains(&parts.len())
            || parts[0] != "0"
            || parts
                .iter()
                .any(|p| p.is_empty() || !p.bytes().all(|c| c.is_ascii_digit()))
            || !matches!(file.layout.as_deref(), None | Some("plain-json"))
        {
            return Err(unsupported());
        }
        let mut groups = file.scene.groups;
        if !file.scene.edges.is_empty() || !file.scene.faces.is_empty() {
            groups.insert(
                0,
                Group {
                    name: Some("Mesh".into()),
                    uid: None,
                    billboard: false,
                    ext: None,
                    edges: file.scene.edges,
                    faces: file.scene.faces,
                },
            );
        }
        if !(1..=formo_api::MAX_GROUP_MEMBERS).contains(&groups.len()) {
            return Err(unsupported());
        }
        let mut doc = Self::default();
        let control = RequestControl::default();
        let mut batch = Batch::new(&doc, Unit::M, false, &control);
        let mut initial = None;
        let mut ids = HashSet::new();
        let mut images = HashMap::<&str, TextureImage>::new();
        let mut palette = Palette::default();
        let mut labels = Vec::new();
        let mut remaining = crate::model::textures::MAX_BYTES;
        for (index, group) in groups.iter().enumerate() {
            if group
                .uid
                .as_ref()
                .is_some_and(|id| id.is_empty() || !ids.insert(id))
            {
                return Err(unsupported());
            }
            let mesh = topology(&group.edges, &group.faces)?;
            let name = group
                .name
                .clone()
                .unwrap_or_else(|| format!("Group {}", index + 1));
            let step = if group.billboard {
                // PlaceFaceMeImage cannot represent per-face paint or soft edges.
                if !mesh.soft.is_empty()
                    || group
                        .faces
                        .iter()
                        .any(|f| f.color.is_some() || f.back.is_some())
                {
                    return Err(unsupported());
                }
                if group.ext.as_ref().is_some_and(|ext| ext.scale_figure)
                    && initial.replace(index).is_some()
                {
                    return Err(unsupported());
                }
                let (origin, picture) = figure(group)?;
                let path = &picture.embed;
                let leaf = path.strip_prefix("textures/").ok_or_else(unsupported)?;
                if leaf.is_empty()
                    || leaf.len() > 255
                    || matches!(leaf, "." | "..")
                    || leaf.contains(['/', '\\', ':'])
                    || leaf.chars().any(char::is_control)
                {
                    return Err(unsupported());
                }
                let metres = [picture.sw, picture.sh];
                // Qt can share one attachment between several placements.
                // Decode it once. Charge every independent native tile.
                let image = if let Some(source) = images.get(path.as_str()) {
                    TextureImage {
                        metres,
                        ..source.clone()
                    }
                } else {
                    let bytes = resource_zip::read_limited(
                        archive.as_mut().ok_or_else(unsupported)?,
                        path,
                        MAX_IMAGE,
                    )
                    .map_err(|_| unsupported())?;
                    let image = decode(&bytes, metres).ok_or_else(unsupported)?;
                    if image.metres != metres {
                        return Err(unsupported());
                    }
                    images.insert(path, image.clone());
                    image
                };
                let [w, h] = image.pixels.map(|n| n as usize);
                let size = w
                    .checked_mul(h)
                    .and_then(|n| n.checked_mul(4))
                    .ok_or_else(unsupported)?;
                remaining = remaining.checked_sub(size).ok_or_else(unsupported)?;
                // Object names need not be unique, but texture keys must be.
                let label = crate::model::batch::name(name)?;
                let key = palette.reserve(&label)?;
                labels.push((index, label));
                Step::PlaceFaceMeImage {
                    name: key,
                    image,
                    origin,
                }
            } else {
                if group.ext.is_some() || group.faces.iter().any(|f| f.texture.is_some()) {
                    return Err(unsupported());
                }
                Step::BuildMesh {
                    alias: None,
                    name: Some(name),
                    origin: [0.; 3],
                    mesh,
                    attributes: palette.attributes(&mut batch, &group.faces)?,
                }
            };
            batch.step(step, None)?;
        }
        if archive.is_some_and(|z| z.len() != images.len() + 1) {
            return Err(unsupported());
        }
        let (mut patch, _) = batch.finish();
        if patch.created.len() != groups.len() {
            return Err(unsupported());
        }
        for (index, label) in labels {
            patch.created[index].object.name = label;
        }
        doc.initial_figure = initial.map(|index| patch.created[index].object.id.clone());
        doc.stage(patch, true)?;
        Ok(doc)
    }
}
