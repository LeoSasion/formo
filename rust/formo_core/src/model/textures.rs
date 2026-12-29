// SPDX-License-Identifier: GPL-3.0-or-later
//! Immutable material images. The renderer only sees decoded, bounded rows.
//! Image identities are transient so replacing a swatch cannot reuse stale GPU data.
use super::{fail, Result};
use base64::{display::Base64Display, engine::general_purpose::STANDARD, Engine};
use formo_api::{Failure, TextureImage};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{collections::BTreeMap, sync::Arc};

pub const MAX_SIDE: u32 = 2048;
pub(super) const MAX_BYTES: usize = 32 * 1024 * 1024;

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
    #[serde(skip)]
    foot: std::sync::OnceLock<f32>,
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
            foot: Default::default(),
        })
    }

    /// Horizontal pivot of an upright cutout, sampled once per immutable tile.
    pub fn foot_fraction(&self) -> f32 {
        *self.foot.get_or_init(|| {
            if !self.alpha { return 0.5; }
            let stride = self.pixels[0] as usize * 4;
            let rows = self.rgba.chunks_exact(stride);
            let opaque = |row: &[u8]| row.iter().skip(3).step_by(4).any(|&a| a >= 128);
            let Some(bottom) = rows.clone().rposition(opaque) else { return 0.5 };
            let top = rows.clone().position(opaque).unwrap_or(bottom);
            let first = bottom - (bottom + 1 - top) / 20;
            let (mut sum, mut count) = (0u64, 0u64);
            for row in rows.take(bottom + 1).skip(first) {
                for (x, &a) in row.iter().skip(3).step_by(4).enumerate() {
                    if a >= 128 {
                        sum += x as u64;
                        count += 1;
                    }
                }
            }
            ((sum as f64 / count as f64 + 0.5) / f64::from(self.pixels[0])) as f32
        })
    }

    pub(super) fn independent_tile(&self) -> Self {
        Self {
            pixels: self.pixels,
            metres: self.metres,
            rgba: self.rgba.clone(),
            id: uuid::Uuid::new_v4().simple().to_string(),
            alpha: self.alpha,
            foot: self.foot.clone(),
        }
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub face_me: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    #[serde(default = "opaque", skip_serializing_if = "is_opaque")]
    pub opacity: u8,
    pub layer: String,
    pub origin: [f64; 3],
    pub u: [f64; 3],
    pub v: [f64; 3],
}

fn opaque() -> u8 { 100 }
fn is_opaque(value: &u8) -> bool { *value == opaque() }

/// Shared world-aligned scale cage. Single pictures keep their own local grips.
#[derive(Clone, Copy)]
pub struct ReferenceBox {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl ReferenceBox {
    pub fn from_images<'a>(images: impl IntoIterator<Item = &'a Reference>) -> Option<Self> {
        let mut bounds = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
        let mut count = 0;
        for image in images {
            for point in image.plane_points() {
                crate::include_position(&mut bounds, point);
            }
            count += 1;
        }
        (count >= 2).then_some(Self { min: bounds[0], max: bounds[1] })
    }

    pub fn spans(self) -> [f64; 3] {
        std::array::from_fn(|i| self.max[i] - self.min[i])
    }

    pub fn pivot(self, anchor: [f64; 3]) -> [f64; 3] {
        let spans = self.spans();
        std::array::from_fn(|i| self.min[i] + spans[i] * anchor[i])
    }

    pub fn scaled(self, image: &Reference, anchor: [f64; 3], factors: [f64; 3]) -> Result<Reference> {
        if !anchor.iter().all(|v| (0.0..=1.).contains(v))
            || !factors.iter().all(|v| v.is_finite() && *v != 0.)
        {
            return fail("scale", "Use a fixed point in the picture box and nonzero factors.");
        }
        let pivot = self.pivot(anchor);
        let point = |p: [f64; 3]| std::array::from_fn(|i| p[i] + (p[i] - pivot[i]) * (factors[i] - 1.));
        let vector = |v: [f64; 3]| std::array::from_fn(|i| v[i] * factors[i]);
        let mut next = image.clone();
        next.origin = point(image.origin);
        next.u = vector(image.u);
        next.v = vector(image.v);
        if !next.valid(next.size()) || !next.precise_corners() {
            return fail("precision", "Check picture size and precision. Use uniform scaling to avoid shear.");
        }
        for (old, new) in image.plane_points().into_iter().zip(next.corners()) {
            let target = point(old);
            if (0..3).any(|i| (f64::from(new[i]) - target[i]).abs() >= 0.00005) {
                return fail("precision", "A scaled image corner loses precision.");
            }
        }
        Ok(next)
    }
}

impl Reference {
    pub(super) const MAX_COUNT: usize = 256;

    pub fn size(&self) -> [f64; 2] {
        [self.u, self.v].map(|a| a.into_iter().map(|x| x * x).sum::<f64>().sqrt())
    }

    fn fitted_size(width: f64, [w, h]: [u32; 2]) -> [f64; 2] {
        [width, width * f64::from(h) / f64::from(w)]
    }

    /// Qt's image-size action restores the raster's original proportions, even
    /// after free placement. Never rescale the shared material tile or pixels.
    pub fn resized(&self, width: f64, pixels: [u32; 2]) -> Option<Self> {
        let [w, h] = self.size();
        let wanted = Self::fitted_size(width, pixels);
        let mut resized = self.clone();
        resized.u = self.u.map(|x| x * (width / w));
        resized.v = self.v.map(|x| x * (wanted[1] / h));
        (resized.valid(wanted) && resized.precise_corners()).then_some(resized)
    }

    pub fn placed(&self, place: &formo_api::Placement) -> Result<Self> {
        let mut image = self.clone();
        image.origin = place.transform_point(self.origin);
        image.u = place.frame.apply(self.u);
        image.v = place.frame.apply(self.v);
        if image.face_me && (image.v[2] <= 0. || image.v[0] != 0. || image.v[1] != 0. || image.u[2] != 0.) {
            return fail("reference_image", "Keep camera-facing pictures upright.");
        }
        if !image.valid(image.size()) || !image.precise_corners() {
            return fail("precision", "This placement would distort the picture.");
        }
        Ok(image)
    }

    pub(super) fn plane_points(&self) -> [[f64; 3]; 4] {
        use sculta_core::math::Vec3 as V;
        let [o, u, v] = [self.origin, self.u, self.v].map(V::from_array);
        [o, o + u, o + u + v, o + v].map(|p| p.to_array())
    }

    pub(super) fn precise_corners(&self) -> bool {
        self.plane_points().into_iter().all(|p| {
            super::geometry::precise_point(p, "Image corner loses precision.").is_ok()
        })
    }

    /// Preview and commit use the same signed turn. FM stores the precise
    /// plane, while the viewport must represent each independently turned corner.
    pub fn rotated(
        &self,
        pivot: [f64; 3],
        axis: formo_api::RotationAxis,
        degrees: f64,
        tile: &Tile,
    ) -> Result<Self> {
        if !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&degrees) || degrees % 360. == 0. {
            return fail("rotation", "Use a nonzero turn in the supported degree range.");
        }
        let turn = super::geometry::Orientation::about(axis, degrees)?;
        let mut next = self.clone();
        next.origin = turn.pivoted(self.origin, pivot)?.1;
        next.u = turn.apply(self.u);
        next.v = turn.apply(self.v);
        if !next.valid(self.size()) || !next.valid_for_tile(tile) || !next.precise_corners() {
            return fail("precision", "The rotated image loses its size or location.");
        }
        let corners = next.corners();
        for (start, end) in self.plane_points().into_iter().zip(corners) {
            let (_, exact) = turn.pivoted(start, pivot)?;
            if (0..3).any(|i| (f64::from(end[i]) - exact[i]).abs() >= 0.00005) {
                return fail("precision", "A rotated image corner loses precision.");
            }
        }
        if corners == self.corners() {
            return fail("unchanged", "Reference rotation is unchanged at display precision.");
        }
        Ok(next)
    }

    /// Fractional coordinates stay relative to the original plane even for
    /// mirrored axes. Preview and commit never derive a pivot from screen pixels.
    pub fn scaled(&self, anchor: [f64; 2], factors: [f64; 2]) -> Result<Self> {
        use sculta_core::math::Vec3 as V;
        if !anchor.iter().all(|v| (0.0..=1.).contains(v))
            || !factors.iter().all(|v| v.is_finite() && *v != 0.)
        {
            return fail("scale", "Use a fixed point on the picture and nonzero factors.");
        }
        let [o, u, v] = [self.origin, self.u, self.v].map(V::from_array);
        let [x, y] = anchor;
        let [a, b] = factors;
        let pivot = o + u * x + v * y;
        let mut next = self.clone();
        next.origin = (o + u * (x * (1. - a)) + v * (y * (1. - b))).to_array();
        next.u = (u * a).to_array();
        next.v = (v * b).to_array();
        let [w, h] = self.size();
        if !next.valid([w * a.abs(), h * b.abs()]) || !next.precise_corners() {
            return fail("precision", "Check the picture dimensions and corner precision.");
        }
        let corners = next.corners();
        for ([s,t], p) in [[0.,0.], [1.,0.], [1.,1.], [0.,1.]].into_iter().zip(corners) {
            let target = (pivot + u * ((s - x) * a) + v * ((t - y) * b)).to_array();
            if (0..3).any(|i| (f64::from(p[i]) - target[i]).abs() >= 0.00005) {
                return fail("precision", "A scaled image corner loses precision.");
            }
        }
        if corners == self.corners() {
            return fail("unchanged", "Image scale is unchanged at display precision.");
        }
        Ok(next)
    }

    pub(super) fn valid_figure(&self, [w, h]: [f64; 2], pixels: [u32; 2]) -> bool {
        self.origin == [-w / 2., 0., 0.] && self.u == [w, 0., 0.] && self.v == [0., 0., h]
            && pixels.iter().all(|&v| v > 0) && self.valid([w, h]) && self.precise_corners()
            && self.opacity == 100 && self.valid(Self::fitted_size(w, pixels))
    }

    pub(super) fn valid_for_tile(&self, tile: &Tile) -> bool {
        self.valid(tile.metres) || (self.valid(self.size()) && self.precise_corners())
    }

    pub(super) fn matches_tile_or_pixels(&self, tile: &Tile) -> bool {
        self.valid(tile.metres)
            || (self.valid(Self::fitted_size(self.size()[0], tile.pixels)) && self.precise_corners())
    }

    /// Retain the precise plane and require the same visible displacement at all four corners.
    pub fn translated(&self, delta: [f64; 3], tile: &Tile) -> Option<Self> {
        if delta.iter().map(|d| d * d).sum::<f64>() <= 1e-8 {
            return None;
        }
        let mut moved = self.clone();
        moved.origin = std::array::from_fn(|i| self.origin[i] + delta[i]);
        if !moved.valid_for_tile(tile) {
            return None;
        }
        for (old, new) in self.corners().into_iter().zip(moved.corners()) {
            super::geometry::point(new.map(f64::from)).ok()?;
            if (0..3).any(|i| (f64::from(new[i]) - f64::from(old[i]) - delta[i]).abs() >= 0.00005) {
                return None;
            }
        }
        Some(moved)
    }

    pub fn corners(&self) -> [[f32; 3]; 4] {
        self.plane_points().map(|p| p.map(|x| x as f32))
    }

    pub(super) fn valid(&self, metres: [f64; 2]) -> bool {
        use sculta_core::math::Vec3 as V;
        let [u, v] = [self.u, self.v].map(V::from_array);
        if !(5..=100).contains(&self.opacity) {
            return false;
        }
        let lengths = self.size();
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

    /// Anchor the mesh at the reference origin. Reuse the tracing plane's
    /// signed axes on both sides, including after a reflection or free resize.
    pub(super) fn textured_face(&self, material: &str) -> Result<super::Mesh> {
        let mut local = self.clone();
        local.origin = [0.; 3];
        let points = local.plane_points();
        for p in points {
            if !(0..3).all(|i| super::geometry::placement_fits(self.origin[i], p[i])) {
                return fail("precision", "The image corners lose precision in this group.");
            }
        }
        let mut mesh = super::Mesh::explicit(formo_api::MeshTopology {
            points: points.to_vec(),
            faces: vec![vec![vec![0, 1, 2, 3]]],
            ..Default::default()
        }, 1., &mut Vec::new())?;
        let mut attrs = formo_api::MeshAttributes::default();
        let uv = local.sample().uv;
        let wire = mesh.wire();
        validate(&wire.points, &wire.faces[0], uv)?;
        for (&i, [s, t]) in wire.faces[0].iter().zip([[0.,0.],[1.,0.],[1.,1.],[0.,1.]]) {
            let [x,y,z] = wire.points[i];
            let [a,b,c,d,e,f,g,h] = uv;
            if (a*x+b*y+c*z+d-s).abs().max((e*x+f*y+g*z+h-t).abs()) > 1e-6 {
                return fail("precision", "Texture alignment would change at file precision.");
            }
        }
        drop(wire);
        attrs.faces.push(formo_api::FaceAttributes {
            face: 0,
            material: Some(material.into()),
            back_material: Some(material.into()),
            texture: Some(map(uv)),
            back_texture: Some(map(uv)),
            ..Default::default()
        });
        mesh.set_attributes(attrs);
        Ok(mesh)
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
    /// Reserve against all pending imports as well as the live library.
    /// The temporary index shares immutable pixels with the original.
    pub(super) fn import_tiles<'a>(
        &self,
        tiles: impl Iterator<Item = (&'a str, &'a Arc<Tile>)>,
    ) -> Result<Vec<Change>> {
        let mut pending = self.clone();
        let mut changes = Vec::new();
        for (name, tile) in tiles {
            if pending.get(name).is_some() {
                return fail("material_conflict", "Never overwrite an existing image on insertion.");
            }
            pending.check(name, tile)?;
            pending.0.insert(name.to_owned(), Arc::clone(tile));
            changes.push(Change {
                name: name.to_owned(),
                exchange: Some(Arc::clone(tile)),
                removing: false,
            });
        }
        Ok(changes)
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
