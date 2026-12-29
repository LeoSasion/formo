// SPDX-License-Identifier: GPL-3.0-or-later
//! The legacy curve is a run of authored segments with one shared curve ID.
//! A sector has two additional straight edges. No radius is inferred from a stroke.
use super::{
    coordinate, fail, point, Mesh, Orientation, Point, Result, WireMesh, DISPLAY_TOLERANCE_M,
};
use crate::model::{explicit, linework, profile};
use std::sync::Arc;

impl WireMesh {
    pub(in crate::model) fn stroke_segments(&self) -> Option<usize> {
        (self.explicit.is_none()
            && self.cylinder.is_none()
            && self.radial.is_none()
            && !self.edge_roles.is_empty())
        .then(|| self.edge_roles.iter().filter(|&&v| v == 1).count())
    }
}

impl Mesh {
    pub(in crate::model) fn curve_count(&self) -> u8 {
        self.wire_mesh
            .as_ref()
            .and_then(|w| w.edge_roles.iter().max())
            .copied()
            .unwrap_or(0)
    }

    pub(in crate::model) fn stroke_segments(&self) -> Option<usize> {
        self.wire_mesh.as_ref()?.stroke_segments()
    }

    pub(in crate::model) fn next_curve_role(roles: &[u8]) -> Result<u8> {
        match roles.iter().copied().max().unwrap_or(0).checked_add(1) {
            Some(next) => Ok(next),
            None => fail(
                "wire_capacity",
                "This mesh already has 255 independent curves.",
            ),
        }
    }

    pub(in crate::model) fn wire_circle(&self) -> Option<super::Radial> {
        self.wire_mesh
            .as_ref()?
            .explicit
            .as_ref()?
            .wire_circle
            .as_deref()
            .copied()
    }
    pub(in crate::model) fn tag_wire_circle(&mut self, radial: super::Radial) -> Result<()> {
        self.tag_flat_circle(radial, false)
    }

    pub(in crate::model) fn tag_flat_circle(
        &mut self,
        radial: super::Radial,
        filled: bool,
    ) -> Result<()> {
        if !radial.smooth || radial.height != 0. {
            return fail("curve", "Use a single circular rim.");
        }
        let original = Mesh::regular_profile(radial)?;
        let source = original.wire();
        let Some(data) = self.wire_mesh.as_mut() else {
            return fail("curve", "Missing circular rim.");
        };
        let wire = Arc::make_mut(data);
        let valid_faces = if filled {
            wire.faces == source.faces && wire.holes_at(0).is_empty()
        } else {
            wire.faces.is_empty()
        };
        if !valid_faces
            || !wire.edge_roles.is_empty()
            || wire.edges != source.edges
            || wire.points != source.points
            || (0..wire.edges.len()).any(|e| wire.flags(e) != 0)
        {
            return fail("curve", "Keep every original interval on the circular rim.");
        }
        let Some(info) = wire.explicit.as_mut() else {
            return fail("curve", "Expected a circular wire.");
        };
        if filled {
            wire.radial = Some(radial);
        } else {
            info.wire_circle = Some(Box::new(radial));
        }
        wire.edge_roles = vec![1; wire.edges.len()];
        Ok(())
    }

    // The sweep stores the original rim first and the new cap second.
    // Verify both against the signed local prism before exposing either
    // as an editable circle. Wall edge order is set by face traversal.
    pub(in crate::model) fn tag_round_pull(&mut self, radial: super::Radial) -> Result<()> {
        if !radial.smooth || radial.height == 0. {
            return fail("curve", "Choose a raised circular profile.");
        }
        let prism = Mesh::regular_profile(super::Radial {
            height: radial.height.abs(),
            ..radial
        })?;
        let reference = prism.wire();
        let n = radial.sides as usize;
        let wire = Arc::make_mut(
            self.wire_mesh
                .as_mut()
                .ok_or_else(|| formo_api::Failure::new("curve", "Expected a circular wall."))?,
        );
        let negative = radial.height < 0.;
        if wire.explicit.is_none()
            || !wire.edge_roles.is_empty()
            || wire.points.len() != 2 * n
            || wire.edges.len() != 3 * n
            || wire.faces.len() != n + 2
            || wire
                .points
                .iter()
                .zip(&reference.points)
                .any(|(p, &[x, y, z])| *p != [x, y, if negative { -z } else { z }])
            || wire.points[n][2] != radial.height
            || wire
                .faces
                .iter()
                .zip(reference.faces.iter())
                .enumerate()
                .any(|(i, (face, expected))| {
                    !wire.holes_at(i).is_empty()
                        || if negative {
                            face.iter().ne(expected.iter().rev())
                        } else {
                            face != expected
                        }
                })
            || (0..n).any(|k| {
                wire.edges[k] != reference.edges[k * 3]
                    || wire.edges[n + k] != reference.edges[k * 3 + 1]
            })
            || (0..3 * n).any(|k| wire.flags(k) > u8::from(k >= 2 * n))
            || wire
                .explicit
                .as_ref()
                .unwrap()
                .incidence
                .iter()
                .any(|&count| count != 2)
        {
            return fail(
                "curve",
                "Keep both circular rims and every signed wall interval.",
            );
        }
        wire.edge_roles = vec![0; 3 * n];
        wire.edge_roles[..n].fill(1);
        wire.edge_roles[n..2 * n].fill(2);
        wire.radial = Some(radial);
        Ok(())
    }

    pub(in crate::model) fn crossing(
        &self,
    ) -> Option<crate::model::topology::join::crossing::Crossing> {
        self.wire_mesh
            .as_ref()?
            .explicit
            .as_ref()?
            .crossing
            .as_deref()
            .copied()
    }
    pub(in crate::model) fn tag_crossing(
        &mut self,
        crossing: crate::model::topology::join::crossing::Crossing,
    ) -> Result<()> {
        let roles = crossing.roles(&crate::model::topology::local(self)?)?;
        let Some(data) = self.wire_mesh.as_mut() else {
            return fail("curve", "Missing circular profiles.");
        };
        let wire = Arc::make_mut(data);
        let Some(info) = wire.explicit.as_mut() else {
            return fail("curve", "Keep the shared diameter.");
        };
        info.crossing = Some(Box::new(crossing));
        wire.edge_roles = roles;
        Ok(())
    }

    /// A closed analytic section is retained in the original local XY
    /// frame. It is not an open stroke and must not enter open-run edits.
    pub(in crate::model) fn section_circle(&self) -> Option<super::Radial> {
        self.edits.as_ref()?.section_circle
    }

    pub(in crate::model) fn equator(&self) -> Option<super::Radial> {
        self.edits.as_ref()?.equator
    }

    pub(in crate::model) fn tag_section(
        &mut self,
        radial: super::Radial,
        equator: Option<super::Radial>,
    ) -> Result<()> {
        let shared = if let Some(disk) = equator {
            use crate::model::topology;
            let graph = topology::local(self)?;
            let shared = topology::join::equator::verify(&graph, radial, disk)?;
            if shared.iter().any(|i| graph.soft.binary_search(i).is_ok()) {
                return fail("curve", "Keep the three-sided equator visible.");
            }
            shared
        } else {
            Vec::new()
        };
        let Some(data) = self.wire_mesh.as_mut() else {
            return fail("curve", "Missing section mesh.");
        };
        let wire = Arc::make_mut(data);
        if !radial.smooth
            || radial.height != 0.
            || wire.explicit.is_none()
            || !wire.edge_roles.is_empty()
        {
            return fail("curve", "Use an explicit shell with a circular section.");
        }
        let original = Mesh::regular_profile(radial)?;
        let source = original.wire();
        if !wire.edges.starts_with(&source.edges)
            || !wire.points.starts_with(&source.points)
            || equator.is_none()
                && wire
                    .explicit
                    .as_ref()
                    .unwrap()
                    .incidence
                    .iter()
                    .any(|&n| n != 2)
        {
            return fail(
                "curve",
                "Keep the complete directed circular section and both incident faces.",
            );
        }
        wire.edge_roles = vec![0; wire.edges.len()];
        wire.edge_roles[..source.edges.len()].fill(1);
        for e in shared {
            wire.edge_roles[e] = 2;
        }
        self.edit_data().section_circle = Some(radial);
        self.edit_data().equator = equator;
        Ok(())
    }

    /// Explicit meshes carry ordinary edge history and ordered curve runs.
    pub(in crate::model) fn wire_roles(&self) -> Option<&[u8]> {
        let wire = self.wire_mesh.as_ref()?;
        (wire.explicit.is_some()
            && self.section_circle().is_none()
            && self.crossing().is_none()
            && self.wire_circle().is_none()
            && wire.radial.is_none()
            && !wire.edge_roles.is_empty())
        .then_some(&wire.edge_roles)
    }

    pub(in crate::model) fn tag_wire(&mut self, roles: Vec<u8>) -> Result<()> {
        let Some(data) = self.wire_mesh.as_mut() else {
            return fail("curve", "Expected an explicit wire.");
        };
        let wire = Arc::make_mut(data);
        if wire.explicit.is_none()
            || roles.len() != wire.edges.len()
            || !roles.contains(&1)
            || (0..roles.len()).any(|i| wire.flags(i) & 2 != 0)
        {
            return fail("curve", "Keep the original visible wire edges.");
        }
        if crate::model::topology::circular::closed(&wire.edges, &roles) {
            crate::model::topology::circular::verify(wire, &roles)?;
            wire.edge_roles = roles;
            return Ok(());
        }
        // Loose branches can meet a curve at any vertex. Only edges on
        // surfaces contribute to the incidence of a swept wall.
        let incidence = &wire.explicit.as_ref().unwrap().incidence;
        let mut degree = vec![0usize; wire.points.len()];
        for (edge, &uses) in wire.edges.iter().zip(incidence.iter()) {
            if uses != 0 {
                for &v in edge {
                    degree[v] += 1;
                }
            }
        }
        let soft = (0..roles.len()).any(|i| wire.flags(i) != 0);
        let sections = soft
            || (incidence.iter().all(|&v| v == 2 || v == 0)
                && roles
                    .windows(2)
                    .enumerate()
                    .any(|(i, w)| w[0] != 0 && w[0] == w[1] && degree[wire.edges[i][1]] == 4));
        let mut visited = vec![0u8; wire.points.len()];
        let mut first = 0;
        let mut previous = 0u8;
        let mut divided = Vec::new();
        let mut swept = [false; 256];
        let mut intermediate = [false; 256];
        while first < roles.len() {
            let role = roles[first];
            if role == 0 {
                first += 1;
                continue;
            }
            let count = roles[first..].iter().take_while(|&&r| r == role).count();
            let edges = &wire.edges[first..first + count];
            if previous.checked_add(1) != Some(role)
                || count > 720
                || std::iter::once(edges[0][0])
                    .chain(edges.iter().map(|e| e[1]))
                    .any(|v| std::mem::replace(&mut visited[v], role) == role)
                || edges.windows(2).any(|w| w[0][1] != w[1][0])
            {
                return fail(
                    "wire_endpoint",
                    "Keep the curve as a single ordered open path.",
                );
            }
            if sections {
                first += count;
                previous = role;
                continue;
            }
            let on_surface = incidence[first..first + count].iter().any(|&n| n != 0);
            let uses = &incidence[first..first + count];
            if uses.iter().all(|&n| n == 1 || n == 2)
                && (edges.windows(2).any(|w| degree[w[0][1]] >= 4)
                    || uses.iter().all(|&n| n == 1)
                        && edges.windows(2).any(|w| degree[w[0][1]] == 3)
                    || uses.windows(2).any(|w| w[0] != w[1]))
            {
                divided.push(first..first + count);
            } else if on_surface && edges.windows(2).any(|w| degree[w[0][1]] != 2) {
                // A lower ledge has one spine below and one above every
                // internal joint. Require that exact strip again below.
                let d = degree[edges[0][1]];
                if !(3..=4).contains(&d)
                    || edges.windows(2).any(|w| degree[w[0][1]] != d)
                    || wire.faces.is_empty()
                {
                    return fail("wire_endpoint", "Keep the complete ordered curve.");
                }
                swept[usize::from(role)] = true;
                intermediate[usize::from(role)] = d == 4;
            } else if !wire.faces.is_empty() {
                // A partition is used in opposite directions. A rounded
                // exterior has exactly one directed use along the outline.
                let mut directions = [0usize; 2];
                for ring in wire.faces.iter().chain(wire.holes.iter().flatten()) {
                    for (reverse, dir) in directions.iter_mut().enumerate() {
                        let first_edge = if reverse == 0 {
                            edges[0]
                        } else {
                            edges[count - 1]
                        };
                        let Some(at) = ring.iter().position(|&v| v == first_edge[reverse]) else {
                            continue;
                        };
                        if (0..count).all(|k| {
                            let e = if reverse == 0 {
                                edges[k]
                            } else {
                                edges[count - 1 - k]
                            };
                            ring[(at + k + 1) % ring.len()] == e[1 - reverse]
                        }) {
                            *dir += 1;
                        }
                    }
                }
                let uses = directions.iter().sum::<usize>();
                // An endpoint can meet a face boundary without any of
                // the run itself belonging to that face. In this case
                // every segment must have zero face uses.
                if directions.iter().any(|&n| n > 1)
                    || wire.explicit.as_ref().unwrap().incidence[first..first + count]
                        .iter()
                        .any(|&n| n != uses)
                {
                    return fail("arc_partition", "Keep both sides of the original arc.");
                }
            }
            first += count;
            previous = role;
        }
        if sections {
            use crate::model::topology;
            let mesh = topology::local_wire(wire)?;
            topology::follow::verify_sections(&mesh, &roles)?;
        } else if swept.contains(&true) || !divided.is_empty() {
            crate::model::topology::verify_arc_walls(wire, &roles, swept, intermediate, divided)?;
        }
        wire.edge_roles = roles;
        Ok(())
    }

    /// Require the original directed path. Otherwise a curve tag could be
    /// silently attached to a different branch or the spokes of a sector.
    pub(in crate::model) fn tag_stroke(&mut self, count: usize) -> Result<()> {
        let raised = self.is_solid();
        let Some(data) = self.wire_mesh.as_mut() else {
            return fail("curve", "A curve needs an ordered path.");
        };
        let wire = Arc::make_mut(data);
        let open = wire.faces.is_empty();
        let n = wire.points.len() / if raised { 2 } else { 1 };
        let sides = if open { n - 1 } else { n };
        let stride = if raised { 3 } else { 1 };
        if !(1..=720).contains(&count)
            || (count != sides && (open || count < 2 || count + 2 != sides))
            || wire.edges.len() != sides * stride
            || !wire.holes.is_empty()
            || (0..sides).any(|i| wire.edges[i * stride] != [i, (i + 1) % n])
        {
            return fail("curve", "Use an unbranched curve or a closed outline.");
        }
        wire.edge_roles = vec![0; wire.edges.len()];
        for i in 0..count {
            wire.edge_roles[i * stride] = 1;
            if raised {
                wire.edge_roles[i * stride + 1] = 2;
            }
        }
        Ok(())
    }

    pub(in crate::model) fn stroke(
        mut points: Vec<Point>,
        center: Option<Point>,
        scale: f64,
    ) -> Result<(Self, Orientation)> {
        if !(2..=721).contains(&points.len()) {
            return fail("curve", "Supply 2 to 721 ordered points.");
        }
        let count = points.len() - 1;
        let closed = points[0] == points[count];
        if let Some(center) = center {
            if closed || count < 2 {
                return fail("curve", "Choose a distinct start and end for the sector.");
            }
            points.push(center);
        } else if closed {
            points.pop();
        }
        for p in &mut points {
            *p = p.map(|v| v * scale);
            point(*p)?;
        }
        let origin = points[0];
        let stored = point(origin)?;
        let mut frame = Orientation::default();
        let local = |p: &Point| std::array::from_fn(|i| p[i] - origin[i]);
        let mut mesh = if closed || center.is_some() {
            if !(3..=profile::MAX_CORNERS).contains(&points.len()) {
                return fail("curve", "Use 3 to 512 corners for a closed curve.");
            }
            let ids = (0..points.len()).collect::<Vec<_>>();
            let (_, normal, _) = explicit::plane(&points, &ids)?;
            frame = Orientation::on_plane(formo_api::WorkPlane {
                normal: normal.to_array(),
                x_hint: Some(local(&points[1])),
            })?;
            let inverse = frame.rows().transposed();
            let vertices = points
                .iter()
                .map(|p| {
                    let [x, y, _] = inverse.apply(local(p));
                    [x, y]
                })
                .collect();
            Self::from_graph(profile::build(vertices, vec![], 1.)?)
        } else {
            Self::from_graph(linework::build(
                points.iter().map(local).collect(),
                None,
                1.,
            )?)
        };
        mesh.tag_stroke(count)?;
        let wire = mesh.wire();
        if wire.points.len() != points.len() {
            return fail("curve", "Cannot preserve the ordered vertices.");
        }
        for (&p, goal) in wire.points.iter().zip(points) {
            let delta = frame.apply(p);
            for i in 0..3 {
                if (coordinate(stored[i] + delta[i])? - goal[i]).abs() >= DISPLAY_TOLERANCE_M {
                    return fail("precision", "Cannot preserve the curve on this plane.");
                }
            }
        }
        Ok((mesh, frame))
    }
}
