// SPDX-License-Identifier: GPL-3.0-or-later
//! Immutable material images. The renderer only sees decoded, bounded rows.
//! Image identities are transient so replacing a swatch cannot reuse stale GPU data.
use super::{fail, Result};
use base64::{display::Base64Display, engine::general_purpose::STANDARD, Engine};
use formo_api::{Failure, TextureImage};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{collections::BTreeMap, sync::Arc};

pub const MAX_SIDE: u32 = 2048;
const MAX_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug, Serialize)]
pub struct Tile {
    pub pixels: [u32; 2],
    pub metres: [f64; 2],
    #[serde(serialize_with = "encode")]
    pub rgba: Arc<[u8]>,
    #[serde(skip)]
    pub id: String,
    #[serde(skip)]
    pub alpha: bool,
}

fn encode<S: Serializer>(v: &[u8], s: S) -> std::result::Result<S::Ok, S::Error> {
    s.collect_str(&Base64Display::new(v, &STANDARD))
}

fn invalid() -> Failure {
    Failure::new(
        "texture",
        "Use a valid RGBA image up to 2048 pixels per side and a positive tile size.",
    )
}

impl Tile {
    pub fn from_image(image: TextureImage) -> Result<Self> {
        let TextureImage {
            pixels,
            metres,
            rgba,
        } = image;
        if !pixels.iter().all(|v| (1..=MAX_SIDE).contains(v))
            || !metres.iter().all(|v| (0.0001..=1e5).contains(v))
        {
            return Err(invalid());
        }
        let size = (pixels[0] * pixels[1] * 4) as usize;
        if rgba.len() != size.div_ceil(3) * 4 {
            return Err(invalid());
        }
        let bytes = STANDARD.decode(rgba).map_err(|_| invalid())?;
        if bytes.len() != size {
            return Err(invalid());
        }
        Self::from_pixels(pixels, metres, bytes)
    }
    pub fn from_pixels(pixels: [u32; 2], metres: [f64; 2], bytes: Vec<u8>) -> Result<Self> {
        if !pixels.iter().all(|v| (1..=MAX_SIDE).contains(v))
            || !metres.iter().all(|v| (0.0001..=1e5).contains(v))
            || bytes.len() != (pixels[0] * pixels[1] * 4) as usize
        {
            return Err(invalid());
        }
        let alpha = bytes.iter().skip(3).step_by(4).any(|&v| v != 255);
        Ok(Self {
            pixels,
            metres,
            rgba: bytes.into(),
            id: uuid::Uuid::new_v4().simple().to_string(),
            alpha,
        })
    }

    pub(super) fn faded(&self, percent: u8) -> Result<Self> {
        let mut bytes = self.rgba.to_vec();
        for alpha in bytes.iter_mut().skip(3).step_by(4) {
            *alpha = ((u16::from(*alpha) * u16::from(percent) + 50) / 100) as u8;
        }
        Self::from_pixels(self.pixels, self.metres, bytes)
    }

    pub fn mapping(&self, normal: [f64; 3], map: Option<&formo_api::TextureMap>) -> [f64; 8] {
        map.and_then(|m| m.uvw).unwrap_or_else(|| {
            let [[a, b, c], [d, e, f]] = self.gradients(normal);
            [a, b, c, 0., d, e, f, 0.]
        })
    }

    /// U and V gradients in definition space. Image row zero is at the top.
    pub fn gradients(&self, normal: [f64; 3]) -> [[f64; 3]; 2] {
        let (u, v) = crate::texture_axes::world_axes(normal);
        let [w, h] = self.metres;
        [[u.0 / w, u.1 / w, u.2 / w], [v.0 / h, v.1 / h, v.2 / h]]
    }
}

/// A construction image is a placed raster, never editable mesh geometry.
/// Its unique material owns the bounded pixels and follows resource renames.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    pub material: String,
    #[serde(default = "opaque", skip_serializing_if = "is_opaque")]
    pub opacity: u8,
    pub layer: String,
    pub origin: [f64; 3],
    pub u: [f64; 3],
    pub v: [f64; 3],
}

fn opaque() -> u8 { 100 }
fn is_opaque(value: &u8) -> bool { *value == opaque() }

impl Reference {
    pub(super) const MAX_COUNT: usize = 256;

    pub fn corners(&self) -> [[f32; 3]; 4] {
        use sculta_core::math::Vec3 as V;
        let [o, u, v] = [self.origin, self.u, self.v].map(V::from_array);
        [o, o + u, o + u + v, o + v].map(|p| p.to_array().map(|x| x as f32))
    }

    pub(super) fn valid(&self, metres: [f64; 2]) -> bool {
        use sculta_core::math::Vec3 as V;
        let [u, v] = [self.u, self.v].map(V::from_array);
        if !(5..=100).contains(&self.opacity) {
            return false;
        }
        let lengths = [u, v].map(|a| a.dot(a).sqrt());
        if !lengths.into_iter().zip(metres).all(|(l, m)| {
            (0.0001..=1e5).contains(&l) && (l - m).abs() <= 1e-6 * l
        }) || u.dot(v).abs() > 1e-6 * lengths[0] * lengths[1] {
            return false;
        }
        let corners = self.corners();
        if !corners.iter().flatten().all(|p| p.is_finite()) {
            return false;
        }
        let [a, b, c, d] = corners.map(|p| V::from_array(p.map(f64::from)));
        // Reject placements that lose a short side at viewport precision.
        [b - a, c - d, d - a, c - b].into_iter().zip([u, u, v, v]).all(|(stored, axis)| {
            let error = stored - axis;
            error.dot(error) <= 1e-8 * axis.dot(axis)
        })
    }

    pub fn sample(&self) -> Sample {
        use sculta_core::math::Vec3 as V;
        let [o, u, v] = [self.origin, self.u, self.v].map(V::from_array);
        let n = u.cross(v).normalized();
        let det = u.dot(v.cross(n));
        let row = |g: V| {
            let [x, y, z] = g.to_array();
            [x, y, z, -g.dot(o)]
        };
        let [a, b, c, s] = row(v.cross(n) / det);
        let [d, e, f, t] = row(n.cross(u) / det);
        let mut sample = Sample::new(
            formo_api::Placement {
                origin: [0.; 3],
                frame: formo_api::Frame([[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]),
            },
            self.origin, n.to_array(), [a, b, c, s, d, e, f, t],
        );
        sample.reference_opacity = (self.opacity < 100).then_some(self.opacity);
        sample
    }
}

/// Sampled appearance survives a new target pick without keeping the source mesh alive.
pub struct Sample {
    pub reference_opacity: Option<u8>,
    place: formo_api::Placement,
    anchor: [f64; 3],
    normal: [f64; 3],
    uv: [f64; 8],
}

fn basis(normal: [f64; 3]) -> [sculta_core::math::Vec3; 2] {
    let (u, v) = crate::texture_axes::world_axes(normal);
    [u, v].map(|(x, y, z)| sculta_core::math::Vec3::from_array([x, y, z]))
}

impl Sample {
    pub(super) fn new(
        place: formo_api::Placement,
        anchor: [f64; 3],
        normal: [f64; 3],
        uv: [f64; 8],
    ) -> Self {
        Self {
            reference_opacity: None,
            place,
            anchor,
            normal,
            uv,
        }
    }

    pub(super) fn project(
        &self,
        place: &formo_api::Placement,
        normal: [f64; 3],
        points: &[[f64; 3]],
        outer: &[usize],
    ) -> [f64; 8] {
        use sculta_core::math::Vec3 as V;
        // Plane normals and texture gradients are covectors. Keep the
        // gradient magnitudes so a scaled occurrence retains its tile size.
        let source = self.place.frame.inverse_axes().transposed();
        let target = place.frame.inverse_axes().transposed();
        let [a, b, c, s, d, e, f, t] = self.uv;
        let n = V::from_array(source.axis_travel(self.normal).0);
        let m = V::from_array(target.axis_travel(normal).0);
        let [u, v] = [[a, b, c], [d, e, f]].map(|g| V::from_array(source.apply(g)));
        let anchor = V::from_array(self.place.transform_point(self.anchor));
        let coplanar = m.dot(n).abs() >= 1. - 1e-9
            && outer.iter().all(|&i| {
                (V::from_array(place.transform_point(points[i])) - anchor)
                    .dot(n)
                    .abs()
                    <= 1e-4
            });
        let [gu, gv] = if coplanar {
            [u, v]
        } else {
            // Preserve the dual tile lengths and U turn. A new plane has no
            // shared translation, shear or mirrored axis with the sample.
            let det = u.dot(v.cross(n));
            let du = v.cross(n) / det;
            let dv = n.cross(u) / det;
            let [x, y] = basis(n.to_array());
            let (sin, cos) = du.dot(y).atan2(du.dot(x)).sin_cos();
            let [x, y] = basis(m.to_array());
            [
                (x * cos + y * sin) / du.dot(du).sqrt(),
                (y * cos - x * sin) / dv.dot(dv).sqrt(),
            ]
        };
        let local = |g: V, offset: f64| {
            let [x, y, z] = place.frame.transposed().apply(g.to_array());
            let q = V::from_array(place.origin);
            let w = if coplanar {
                offset + g.dot(q - V::from_array(self.place.origin))
            } else {
                g.dot(q)
            };
            [x, y, z, w]
        };
        let [a, b, c, s] = local(gu, s);
        let [d, e, f, t] = local(gv, t);
        [a, b, c, s, d, e, f, t]
    }
}

#[cfg(test)]
#[test]
fn sampling_between_scaled_occurrences_preserves_world_uv_and_phase() {
    use formo_api::{Frame, Placement};
    let source = Placement {
        frame: Frame([[2., 0., 0.], [0., 0.5, 0.], [0., 0., 4.]]),
        origin: [2., 3., 0.],
    };
    let target = Placement {
        frame: Frame([[0., -3., 0.], [1., 0., 0.], [0., 0., 2.]]),
        origin: [4., 4., 0.],
    };
    let z = [0., 0., 1.];
    let points = [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.]];
    let sample = Sample::new(
        source,
        points[0],
        z,
        [1., 0., 0., 0.25, 0., 1., 0., 0.5],
    );
    assert_eq!(
        sample.project(&target, z, &points, &[0, 1, 2]),
        [0., -1.5, 0., 1.25, 2., 0., 0., 2.5]
    );
}

#[cfg(test)]
#[test]
fn sampling_uses_world_planes_and_preserves_tile_sizes_on_a_perpendicular_wall() {
    use formo_api::{Frame, Placement};
    let source = Placement {
        frame: Frame([[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]),
        origin: [0., 0., 0.],
    };
    let z = [0., 0., 1.];
    let points = [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.]];
    let sample = Sample::new(
        source.clone(),
        points[0],
        z,
        [2., 0., 0., 0.3, 0., 4., 0., 0.7],
    );
    let reflected = Placement {
        frame: Frame([[-1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]),
        origin: [5., 0., 0.],
    };
    let a = sample.project(&reflected, z, &points, &[0, 1, 2]);
    assert_eq!(a, [-2., 0., 0., 10.3, 0., 4., 0., 0.7]);
    let wall = Placement {
        frame: Frame([[1., 0., 0.], [0., 0., -1.], [0., 1., 0.]]),
        origin: [0., 0., 0.],
    };
    let b = sample.project(&wall, z, &points, &[0, 1, 2]);
    assert_eq!(b, [2., 0., 0., 0., 0., 4., 0., 0.]);
}

/// Unfold only the selected soft-connected component. Walking in directed
/// ring order makes the closing seam of a cylinder deterministic.
pub(super) fn wrap(
    wire: &super::geometry::WireMesh,
    seed: usize,
    selected: Option<&[usize]>,
    uv: [f64; 8],
) -> Option<std::collections::BTreeMap<usize, [f64; 8]>> {
    use super::explicit::{boundary, pair, plane};
    use sculta_core::math::Vec3 as V;
    use std::collections::{BTreeMap, HashMap, HashSet};
    let mut maps = BTreeMap::from([(seed, uv)]);
    let rings = |f: usize| std::iter::once(&wire.faces[f]).chain(wire.holes_at(f));
    let allowed = selected.map(|ids| ids.iter().copied().collect::<HashSet<_>>());
    if allowed.as_ref().is_some_and(|set| set.len() <= 1) {
        return Some(maps);
    }
    let mut soft: HashMap<_, Vec<_>> = wire
        .edges
        .iter()
        .enumerate()
        .filter(|(i, _)| wire.flags(*i) & 3 == 1)
        .map(|(_, e)| (pair(*e), Vec::new()))
        .collect();
    if soft.is_empty() {
        return Some(maps);
    }
    for f in 0..wire.faces.len() {
        for edge in rings(f).flat_map(|r| boundary(r)) {
            if let Some(uses) = soft.get_mut(&pair(edge)) {
                uses.push((f, edge));
            }
        }
    }
    let normal = |f: usize| plane(&wire.points, &wire.faces[f]).ok().map(|p| p.1);
    let mut stack = vec![seed];
    while let Some(f) = stack.pop() {
        let from = normal(f)?;
        for edge in rings(f).flat_map(|r| boundary(r)) {
            let Some(uses) = soft.get(&pair(edge)) else {
                continue;
            };
            if uses.len() < 2 {
                continue;
            }
            let [(a, e), (b, h)] = uses.as_slice() else {
                return None;
            };
            if *e != [h[1], h[0]] || a == b {
                return None;
            }
            let next = if *a == f { *b } else { *a };
            if maps.contains_key(&next) || allowed.as_ref().is_some_and(|set| !set.contains(&next))
            {
                continue;
            }
            let to = normal(next)?;
            if from.dot(to) < -0.999 {
                return None;
            }
            let [p, q] = edge.map(|v| V::from_array(wire.points[v]));
            let d = (q - p).normalized();
            // Change the tangent basis about the common edge. Preserve
            // the affine value on the edge, including mirror and shear.
            let mut m = maps[&f];
            for j in [0, 4] {
                let g = V::from_array([m[j], m[j + 1], m[j + 2]]);
                let turned = d * g.dot(d) + to.cross(d) * g.dot(from.cross(d)) + to * g.dot(from);
                let shift = (g - turned).dot(p);
                if ((turned - g).dot(q) + shift).abs() > 1e-8 {
                    return None;
                }
                m[j..j + 3].copy_from_slice(&turned.to_array());
                m[j + 3] += shift;
            }
            validate(&wire.points, &wire.faces[next], m).ok()?;
            maps.insert(next, m);
            stack.push(next);
        }
    }
    Some(maps)
}

#[test]
fn wrapped_texture_crosses_a_hole_rim_both_ways_and_refuses_a_fan() {
    let graph = serde_json::json!({
        "points":[[0,0,0],[4,0,0],[4,4,0],[0,4,0],[1,1,0],[3,1,0],[3,3,0],[1,3,0],[1,1,-1],[3,1,-1]],
        "edges":[[4,5]],"soft":[0],"faces":[[[0,1,2,3],[7,6,5,4]],[[4,5,9,8]]]
    });
    let uv = [-1., 0.5, 0., 0.3, 0.25, 2., 0., 0.4];
    let create = |shape| {
        super::geometry::Mesh::explicit(serde_json::from_value(shape).unwrap(), 1., &mut Vec::new())
            .unwrap()
    };
    let mesh = create(graph.clone());
    let wire = mesh.wire();
    let maps = wrap(&wire, 0, None, uv).unwrap();
    assert_eq!(maps.len(), 2);
    let back = wrap(&wire, 1, None, maps[&1]).unwrap()[&0];
    assert!(back
        .iter()
        .zip(uv)
        .all(|(a, b)| (a - b).abs() <= f64::EPSILON));
    assert_eq!(wrap(&wire, 0, Some(&[0]), uv).unwrap().len(), 1);
    let mut fan = graph;
    fan["faces"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!([[4, 5, 6, 7]]));
    assert!(wrap(&create(fan).wire(), 0, None, uv).is_none());
}

pub(super) fn paint_sample(
    mesh: &formo_api::MeshTopology,
    attrs: &mut formo_api::MeshAttributes,
    owner: Option<&String>,
    material: &str,
    back: bool,
    placements: Vec<(usize, [f64; 8])>,
) -> Result<()> {
    if placements.is_empty() || placements.len() > mesh.faces.len() {
        return fail("face", "Choose original faces for the sampled material.");
    }
    let mut previous = None;
    let mut add = Vec::new();
    let mut changed = false;
    for (face, uv) in placements {
        if previous.is_some_and(|i| face <= i) || face >= mesh.faces.len() {
            return fail("face", "Choose each original face once in order.");
        }
        previous = Some(face);
        validate(&mesh.points, &mesh.faces[face][0], uv)?;
        let row = match attrs.faces.binary_search_by_key(&face, |r| r.face) {
            Ok(i) => &mut attrs.faces[i],
            Err(_) => {
                add.push(formo_api::FaceAttributes {
                    face,
                    ..Default::default()
                });
                add.last_mut().unwrap()
            }
        };
        if row.hidden || row.protected {
            return fail("protected", "Pick a visible painted face.");
        }
        let before = row.clone();
        if back {
            row.back_material = Some(material.into());
            row.back_texture = Some(map(uv));
        } else {
            row.back_material = row.paints(owner)[1].cloned();
            row.material = Some(material.into());
            row.texture = Some(map(uv));
        }
        row.double_sided = false;
        changed |= *row != before;
    }
    if !changed {
        return fail("unchanged", "The sampled texture is already aligned.");
    }
    if !add.is_empty() {
        attrs.faces.extend(add);
        attrs.faces.sort_unstable_by_key(|r| r.face);
    }
    Ok(())
}

pub(super) fn map(uvw: [f64; 8]) -> formo_api::TextureMap {
    formo_api::TextureMap {
        sw: 1.,
        sh: 1.,
        rot: 0.,
        uvw: Some(uvw),
    }
}

pub(super) fn validate(points: &[[f64; 3]], outer: &[usize], m: [f64; 8]) -> Result<()> {
    use sculta_core::math::Vec3;
    let [a, b, c, s, d, e, f, t] = m;
    let u = Vec3::from_array([a, b, c]);
    let v = Vec3::from_array([d, e, f]);
    let (_, n, _) = super::explicit::plane(points, outer)?;
    let lu = u.dot(u).sqrt();
    let lv = v.dot(v).sqrt();
    if !m.into_iter().all(f64::is_finite)
        || !(1e-6..=1e5).contains(&lu)
        || !(1e-6..=1e5).contains(&lv)
        || u.cross(v).dot(n).abs() <= lu * lv * 1e-6
        || outer.iter().any(|&i| {
            let p = Vec3::from_array(points[i]);
            (u.dot(p) + s).abs() > 1e6 || (v.dot(p) + t).abs() > 1e6
        })
    {
        return fail("texture", "Use two independent texture axes on the face.");
    }
    Ok(())
}

#[derive(Default, Debug, Clone)]
pub struct Library(BTreeMap<String, Arc<Tile>>);

#[derive(Debug, Clone)]
pub(super) struct Change {
    pub name: String,
    exchange: Option<Arc<Tile>>,
    pub removing: bool,
}

impl Library {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn get(&self, name: &str) -> Option<&Tile> {
        self.0.get(name).map(AsRef::as_ref)
    }
    pub fn iter(&self) -> impl Iterator<Item = (&String, &Arc<Tile>)> {
        self.0.iter()
    }

    fn check(&self, name: &str, next: &Tile) -> Result<()> {
        if (self.0.len() >= 256 && !self.0.contains_key(name))
            || self
                .iter()
                .filter(|(key, _)| key.as_str() != name)
                .map(|(_, t)| t.rgba.len())
                .sum::<usize>()
                + next.rgba.len()
                > MAX_BYTES
        {
            return fail(
                "limit",
                "Use up to 256 textures totalling 32 MiB of RGBA pixels.",
            );
        }
        Ok(())
    }
    pub(super) fn add_sample(&self, name: String, tile: Tile) -> Result<Change> {
        if self.get(&name).is_some() {
            return fail("material_exists", "Do not replace a texture while sampling.");
        }
        self.check(&name, &tile)?;
        Ok(Change { name, exchange: Some(Arc::new(tile)), removing: false })
    }

    pub(super) fn change(
        &self,
        name: String,
        image: Option<TextureImage>,
    ) -> Result<Option<Change>> {
        let exchange = if let Some(image) = image {
            let tile = Tile::from_image(image)?;
            if self.get(&name).is_some_and(|old| {
                old.metres == tile.metres && old.pixels == tile.pixels && old.rgba == tile.rgba
            }) {
                return Ok(None);
            }
            self.check(&name, &tile)?;
            Some(Arc::new(tile))
        } else {
            if !self.0.contains_key(&name) {
                return Err(invalid());
            }
            None
        };
        Ok(Some(Change {
            name,
            removing: exchange.is_none(),
            exchange,
        }))
    }
    pub(super) fn rename(&mut self, old: &str, new: &str) {
        if let Some(tile) = self.0.remove(old) {
            self.0.insert(new.to_owned(), tile);
        }
    }

    pub(super) fn swap(&mut self, change: &mut Change) {
        change.exchange = match change.exchange.take() {
            Some(next) => self.0.insert(change.name.clone(), next),
            None => self.0.remove(&change.name),
        };
    }
}
impl Serialize for Library {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.collect_seq(self.iter())
    }
}
impl<'de> Deserialize<'de> for Library {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        use serde::de::Error;
        let rows = Vec::<(String, TextureImage)>::deserialize(d)?;
        let mut result = Self::default();
        for (name, data) in rows {
            if result.0.contains_key(&name) {
                return Err(D::Error::custom("Duplicate material image."));
            }
            let tile = Tile::from_image(data).map_err(|e| D::Error::custom(e.message))?;
            result
                .check(&name, &tile)
                .map_err(|e| D::Error::custom(e.message))?;
            result.0.insert(name, Arc::new(tile));
        }
        Ok(result)
    }
}
