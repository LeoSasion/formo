// SPDX-License-Identifier: GPL-3.0-or-later
//! Reduce a proven right prism to its existing planar loop. The caller
//! requires an outward single manifold shell and checks the true surface
//! before reaching this predicate. Metadata alone never enables it.
use crate::{
    model::{analysis::Surface, explicit::project, profile},
    planar::{self, XY},
};
use sculta_core::math::Vec3;
use std::convert::Infallible;

pub(in crate::model::analysis::picking) struct Prism {
    axis: usize,
    ring: Vec<XY>,
}

impl Prism {
    pub(super) fn detect(surface: &Surface, origin: Vec3) -> Option<Self> {
        let mesh = &surface.mesh;
        let [lower, upper, sides @ ..] = mesh.faces.as_slice() else {
            return None;
        };
        let n = lower.verts.len();
        if !(5..=2048).contains(&n)
            || upper.verts.len() != n
            || sides.len() != n
            || mesh.verts.len() != 2 * n
            || !surface.holed.is_empty()
        {
            return None;
        }
        // The first two faces must partition the vertices into disjoint
        // parallel caps. Their order and the sign of the axis are immaterial.
        let point = |v: usize| mesh.verts[v].to_array();
        let axis = (0..3).find(|&i| {
            let a = point(lower.verts[0])[i];
            let b = point(upper.verts[0])[i];
            a != b
                && lower.verts.iter().all(|&v| point(v)[i] == a)
                && upper.verts.iter().all(|&v| point(v)[i] == b)
        })?;
        let mut seen = vec![false; 2 * n];
        for &v in lower.verts.iter().chain(&upper.verts) {
            if std::mem::replace(&mut seen[v], true) {
                return None;
            }
        }
        // Each side must be exactly the swept image of an original
        // cap edge, with both connectors parallel to the same axis.
        let connector = |a: usize, b: usize| {
            point(a)[axis] != point(b)[axis] && project(point(a), axis) == project(point(b), axis)
        };
        for face in sides {
            let &[a, b, c, d] = face.verts.as_slice() else {
                return None;
            };
            let aligned = if point(a)[axis] == point(b)[axis] {
                connector(a, d) && connector(b, c)
            } else {
                point(b)[axis] == point(c)[axis] && connector(a, b) && connector(c, d)
            };
            if !aligned {
                return None;
            }
        }
        let ring: Vec<_> = lower
            .verts
            .iter()
            .map(|&v| project((mesh.verts[v] - origin).to_array(), axis))
            .collect();
        profile::checked_area(&ring).ok()?;
        Some(Self { axis, ring })
    }

    pub(super) fn contains_projection(&self, p: Vec3) -> bool {
        // Surface tolerance and axial bounds were already checked in 3D.
        let Ok(inside) = planar::inside(&self.ring, project(p.to_array(), self.axis), |_, _| {
            Ok::<_, Infallible>(false)
        });
        inside
    }
}
